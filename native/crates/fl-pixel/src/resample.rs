//! Putting selected pixels through a matrix: the Transform tool's pixel half (`src/transform/pixels.ts`). Pure.
//!
//! Pixels can't be turned or squashed without being picked again, so this is lossy, and the tool says so. Two rules keep it honest for pixel
//! art: nothing is ever blended (every pixel that comes out is one of the colours that went in, so a locked palette stays locked), and the
//! work always starts from the original pixels (a session never resamples a resampled picture).
//!
//! - A move by whole pixels, a flip and a quarter turn are exact: nothing is lost.
//! - A stretch or squash picks the nearest pixel (bigger repeats pixels, smaller skips them).
//! - A turn or a skew, in the `Crisp` way, first doubles the art three times with Scale2x (which rounds off the staircase steps without
//!   inventing colours) and then picks the nearest pixel of that, the idea behind RotSprite. The `Plain` way skips the doubling: blockier,
//!   and the same pixel for pixel as the stretch.

use crate::mask::Box4;
use crate::transform::scale2x;

/// A matrix `[a, b, c, d, e, f]` in art pixels (x' = a x + c y + e, y' = b x + d y + f).
pub type Matrix = [f64; 6];

/// How a turn or a slant picks its pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Resample {
    #[default]
    Crisp,
    Plain,
}

impl Resample {
    /// The choice's word (`transform.resample`): anything but `plain` is crisp.
    pub fn of(word: &str) -> Resample {
        if word == "plain" {
            Resample::Plain
        } else {
            Resample::Crisp
        }
    }
}

const EPS: f64 = 1e-9;
const SCALE: f64 = 8.0;

fn near(a: f64, b: f64, e: f64) -> bool {
    (a - b).abs() < e
}

fn near6(a: f64, b: f64) -> bool {
    near(a, b, 1e-6)
}

/// The matrix that undoes `m`, or none when `m` has squashed everything flat (`inverse` in `box.ts`).
pub fn inverse(m: &Matrix) -> Option<Matrix> {
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() < EPS || det.is_nan() {
        return None;
    }
    let a = m[3] / det;
    let b = -m[1] / det;
    let c = -m[2] / det;
    let d = m[0] / det;
    Some([a, b, c, d, -(a * m[4] + c * m[5]), -(b * m[4] + d * m[5])])
}

/// True when the matrix keeps straight lines level (no turn and no slant), so every row stays a row.
pub fn is_square(m: &Matrix) -> bool {
    near6(m[1], 0.0) && near6(m[2], 0.0)
}

/// True when the matrix only moves things by whole pixels: nothing is picked again.
pub fn is_whole_move(m: &Matrix) -> bool {
    near6(m[0], 1.0) && near6(m[3], 1.0) && is_square(m) && near(m[4], m[4].round_ties_up(), 1e-3) && near(m[5], m[5].round_ties_up(), 1e-3)
}

trait JsRound {
    fn round_ties_up(self) -> f64;
}

impl JsRound for f64 {
    /// `Math.round`: halves go up.
    fn round_ties_up(self) -> f64 {
        (self + 0.5).floor()
    }
}

/// True when the result is exact, not picked again: a whole-pixel move, a flip, or a turn by a right angle (on the pixel grid).
pub fn is_lossless(m: &Matrix, b: Box4) -> bool {
    let whole = |v: f64| near(v, v.round_ties_up(), 1e-3);
    let lin = [m[0], m[1], m[2], m[3]];
    let unit = |v: f64| near6(v.abs(), 0.0) || near6(v.abs(), 1.0);
    let axis = (is_square(m) && lin.iter().all(|v| unit(*v))) || (near6(m[0], 0.0) && near6(m[3], 0.0) && lin.iter().all(|v| unit(*v)));
    if !axis {
        return false;
    }
    [(b.x0, b.y0), (b.x1 + 1, b.y1 + 1)].iter().all(|&(x, y)| {
        let (x, y) = (x as f64, y as f64);
        whole(m[0] * x + m[2] * y + m[4]) && whole(m[1] * x + m[3] * y + m[5])
    })
}

/// A picture with only the selected pixels in it, or the selection's own picture: what every preview resamples from.
#[derive(Clone)]
pub struct Img {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

fn px(p: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([p[i * 4], p[i * 4 + 1], p[i * 4 + 2], p[i * 4 + 3]])
}

/// The art inside the box (and a pixel round it) doubled three times with Scale2x. Kept for the next drag over the same pixels.
pub struct Upscaled {
    cur: Vec<u32>,
    cw: usize,
    ch: usize,
    bx: i64,
    by: i64,
    key: Box4,
}

impl Upscaled {
    pub fn new(img: &Img, b: Box4) -> Upscaled {
        let (w, h) = (img.width as i64, img.height as i64);
        let bx = (b.x0 - 1).max(0);
        let by = (b.y0 - 1).max(0);
        let bw = ((w - 1).min(b.x1 + 1) - bx + 1).max(0) as usize;
        let bh = ((h - 1).min(b.y1 + 1) - by + 1).max(0) as usize;
        let mut cur: Vec<u32> = Vec::with_capacity(bw * bh);
        for y in 0..bh {
            for x in 0..bw {
                cur.push(px(&img.pixels, (by as usize + y) * img.width + bx as usize + x));
            }
        }
        let (mut cw, mut ch) = (bw, bh);
        for _ in 0..3 {
            cur = scale2x(&cur, cw, ch);
            cw *= 2;
            ch *= 2;
        }
        Upscaled { cur, cw, ch, bx, by, key: b }
    }

    /// Whether this is the picture of that box (so a drag over the same pixels reuses it).
    pub fn is_for(&self, b: Box4) -> bool {
        self.key == b
    }
}

/// The pixels of `img` inside `b` put through `m` (a matrix in art pixels), everything else clear. `img` holds only the selected pixels, and
/// what lands off the grid is dropped. `up` is the doubled picture for the turning way, made here when it isn't given (`resamplePixels`).
pub fn resample_pixels(img: &Img, b: Box4, m: &Matrix, how: Resample, up: Option<&Upscaled>) -> Vec<u8> {
    let (w, h) = (img.width, img.height);
    let mut out = vec![0u8; img.pixels.len()];
    let Some(inv) = inverse(m) else { return out };
    // The part of the grid the box can land on.
    let corners = [(b.x0, b.y0), (b.x1 + 1, b.y0), (b.x1 + 1, b.y1 + 1), (b.x0, b.y1 + 1)];
    let xs: Vec<f64> = corners.iter().map(|&(x, y)| m[0] * x as f64 + m[2] * y as f64 + m[4]).collect();
    let ys: Vec<f64> = corners.iter().map(|&(x, y)| m[1] * x as f64 + m[3] * y as f64 + m[5]).collect();
    let min = |v: &[f64]| v.iter().cloned().fold(f64::INFINITY, f64::min);
    let max = |v: &[f64]| v.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let x0 = (min(&xs).floor()).max(0.0);
    let x1 = (max(&xs).ceil()).min(w as f64 - 1.0);
    let y0 = (min(&ys).floor()).max(0.0);
    let y1 = (max(&ys).ceil()).min(h as f64 - 1.0);
    if !(x0.is_finite() && x1.is_finite() && y0.is_finite() && y1.is_finite()) {
        return out;
    }
    let smooth = how == Resample::Crisp && !is_square(m);
    let made;
    let up = if smooth {
        match up.filter(|u| u.is_for(b)) {
            Some(u) => Some(u),
            None => {
                made = Upscaled::new(img, b);
                Some(&made)
            }
        }
    } else {
        None
    };
    let (x0, x1, y0, y1) = (x0 as i64, x1 as i64, y0 as i64, y1 as i64);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let (cx, cy) = (x as f64 + 0.5, y as f64 + 0.5);
            let sx = inv[0] * cx + inv[2] * cy + inv[4];
            let sy = inv[1] * cx + inv[3] * cy + inv[5];
            let v = if let Some(u) = up {
                let ux = ((sx - u.bx as f64) * SCALE).floor();
                let uy = ((sy - u.by as f64) * SCALE).floor();
                if ux < 0.0 || uy < 0.0 || ux >= u.cw as f64 || uy >= u.ch as f64 {
                    continue;
                }
                u.cur[uy as usize * u.cw + ux as usize]
            } else {
                let ix = (sx + EPS).floor();
                let iy = (sy + EPS).floor();
                if ix < b.x0 as f64 || iy < b.y0 as f64 || ix > b.x1 as f64 || iy > b.y1 as f64 {
                    continue;
                }
                px(&img.pixels, iy as usize * w + ix as usize)
            };
            if v != 0 {
                let i = (y as usize * w + x as usize) * 4;
                out[i..i + 4].copy_from_slice(&v.to_le_bytes());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn golden() -> serde_json::Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/transform/units.json.gz");
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e} (run NATIVE_GOLDENS=1 npx vitest run test/native/transform.gen.test.ts)", path.display()));
        let mut text = String::new();
        flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut text).unwrap();
        serde_json::from_str::<serde_json::Value>(&text).unwrap()["pixels"].clone()
    }

    fn unb64(s: &str) -> Vec<u8> {
        // The generator writes base64; a tiny decoder keeps this crate free of one.
        let val = |c: u8| match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            _ => 63,
        };
        let mut out = Vec::new();
        let bytes: Vec<u8> = s.bytes().filter(|c| *c != b'=').collect();
        for ch in bytes.chunks(4) {
            let n = ch.iter().fold(0u32, |a, &c| (a << 6) | val(c) as u32) << (6 * (4 - ch.len()));
            out.push((n >> 16) as u8);
            if ch.len() > 2 {
                out.push((n >> 8) as u8);
            }
            if ch.len() > 3 {
                out.push(n as u8);
            }
        }
        out
    }

    fn matrix(v: &serde_json::Value) -> Matrix {
        let a = v.as_array().unwrap();
        std::array::from_fn(|i| a[i].as_f64().unwrap())
    }

    fn box4(v: &serde_json::Value) -> Box4 {
        let n = |k: &str| v[k].as_i64().unwrap();
        Box4 { x0: n("x0"), y0: n("y0"), x1: n("x1"), y1: n("y1") }
    }

    #[test]
    fn the_resampler_makes_todays_pixels() {
        let g = golden();
        let pics: std::collections::HashMap<String, (Img, Box4)> = g["pics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p["name"].as_str().unwrap().to_string(), (Img { width: p["width"].as_u64().unwrap() as usize, height: p["height"].as_u64().unwrap() as usize, pixels: unb64(p["pixels"].as_str().unwrap()) }, box4(&p["box"]))))
            .collect();
        let cases = g["cases"].as_array().unwrap();
        assert!(cases.len() > 100);
        for c in cases {
            let (img, b) = &pics[c["pic"].as_str().unwrap()];
            let how = Resample::of(c["how"].as_str().unwrap());
            let got = resample_pixels(img, *b, &matrix(&c["m"]), how, None);
            assert!(got == unb64(c["out"].as_str().unwrap()), "{} / {} / {:?}: the pixels differ", c["pic"], c["matrix"], how);
        }
    }

    #[test]
    fn the_exactness_questions_answer_as_todays_do() {
        let g = golden();
        for q in g["questions"].as_array().unwrap() {
            let m = matrix(&q["m"]);
            let b = box4(&q["box"]);
            let at = format!("{} / {}", q["matrix"], q["pic"]);
            assert_eq!(is_square(&m), q["square"].as_bool().unwrap(), "{at}: square");
            assert_eq!(is_whole_move(&m), q["whole"].as_bool().unwrap(), "{at}: whole move");
            assert_eq!(is_lossless(&m, b), q["lossless"].as_bool().unwrap(), "{at}: lossless");
        }
    }

    #[test]
    fn a_reused_doubled_picture_gives_the_same_pixels() {
        let g = golden();
        let p = &g["pics"].as_array().unwrap()[0];
        let img = Img { width: p["width"].as_u64().unwrap() as usize, height: p["height"].as_u64().unwrap() as usize, pixels: unb64(p["pixels"].as_str().unwrap()) };
        let b = box4(&p["box"]);
        let up = Upscaled::new(&img, b);
        let m = [0.9, 0.4, -0.4, 0.9, 2.0, 1.0];
        assert!(resample_pixels(&img, b, &m, Resample::Crisp, Some(&up)) == resample_pixels(&img, b, &m, Resample::Crisp, None));
    }
}
