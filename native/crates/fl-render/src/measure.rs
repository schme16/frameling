//! Measuring a picture against the truth, for the seam fix: how far the page shows through where shapes join. The truth is the same
//! document drawn 16 times as big (a seam is a sixteenth as wide) and averaged down, which is close to the coverage each pixel should
//! have; and the measure is how far, in levels of grey out of 255, each pixel is from it.

use serde_json::Value;

use crate::golden::Image;
use crate::{build_scene, render_cpu, CpuOptions, RenderOptions, View};

/// How a picture compares with the truth, over every pixel but the outer ring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leak {
    /// The mean distance, in levels of grey.
    pub mean: f64,
    /// How many pixels are 12 levels or more away: a line a person sees.
    pub lines: usize,
    /// The farthest any pixel is.
    pub furthest: f64,
}

/// A document at `scale` on the CPU back end.
pub fn draw(doc: &Value, scale: f64, opts: &RenderOptions) -> Image {
    let (w, h) = (doc["width"].as_f64().unwrap_or(1.0), doc["height"].as_f64().unwrap_or(1.0));
    render_cpu(&build_scene(doc, 0.0, opts, &View::export(w, h, scale)), CpuOptions::default()).unwrap()
}

/// The coverage each pixel should have: the document drawn 16 times as big with no fixes, averaged down.
pub fn truth(doc: &Value) -> Image {
    let big = draw(doc, 16.0, &RenderOptions { seams: false, dither: false, ..Default::default() });
    let (w, h) = (big.width / 16, big.height / 16);
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0f64; 4];
            for j in 0..16 {
                for i in 0..16 {
                    let p = (((y * 16 + j) * big.width + x * 16 + i) * 4) as usize;
                    let a = big.rgba[p + 3] as f64;
                    for c in 0..3 {
                        acc[c] += big.rgba[p + c] as f64 * a;
                    }
                    acc[3] += a;
                }
            }
            let o = ((y * w + x) * 4) as usize;
            for c in 0..3 {
                out[o + c] = if acc[3] > 0.0 { (acc[c] / acc[3]).round() as u8 } else { 0 };
            }
            out[o + 3] = (acc[3] / 256.0).round() as u8;
        }
    }
    Image { width: w, height: h, rgba: out }
}

fn luma(i: &Image, p: usize) -> f64 {
    0.299 * i.rgba[p] as f64 + 0.587 * i.rgba[p + 1] as f64 + 0.114 * i.rgba[p + 2] as f64
}

/// How far `img` is from `truth`, over the pixels inside the outer ring (the page edge has its own anti-aliasing).
pub fn leak(img: &Image, truth: &Image) -> Leak {
    let (mut sum, mut n, mut lines, mut furthest) = (0.0, 0usize, 0usize, 0.0f64);
    for y in 1..img.height - 1 {
        for x in 1..img.width - 1 {
            let p = ((y * img.width + x) * 4) as usize;
            let d = (luma(img, p) - luma(truth, p)).abs();
            sum += d;
            n += 1;
            lines += (d >= 12.0) as usize;
            furthest = furthest.max(d);
        }
    }
    Leak { mean: sum / n.max(1) as f64, lines, furthest }
}
