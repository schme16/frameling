//! The bits of soft paint maths the dab engine uses (`src/soft/maths.ts`): the narrowest edge, the dither threshold, laying paint
//! over a pixel, mixing towards a colour, and the mirror images of a dab.

use crate::clamp01;
use crate::js_round;

/// The narrowest soft edge a smooth brush gets, in pixels, so even a fully hard brush is not jagged.
pub const MIN_SMOOTH_EDGE: f64 = 0.75;

/// Smooth: see-through pixels, a true soft edge. Crisp: every pixel is all or nothing, dithered so the edge still reads as soft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeMode {
    Smooth,
    Crisp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mirror {
    Off,
    H,
    V,
    Both,
}

const BAYER: [f64; 16] = [0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0];

/// The pixel's four-by-four ordered dither threshold, 0 to 1 (never 0 and never 1).
pub fn threshold(x: i64, y: i64) -> f64 {
    let mx = x.rem_euclid(4);
    let my = y.rem_euclid(4);
    (BAYER[(my * 4 + mx) as usize] + 0.5) / 16.0
}

fn byte(v: f64) -> f64 {
    if v < 0.0 {
        0.0
    } else if v > 255.0 {
        255.0
    } else {
        js_round(v)
    }
}

/// `color` laid over `base` with `cov` of its strength (normal paint). The colour is r, g, b, a as numbers 0 to 255.
pub fn paint_over(base: &[u8; 4], color: &[f64; 4], cov: f64, out: &mut [u8; 4]) {
    let sa = clamp01(cov) * (color[3] / 255.0);
    let ba = base[3] as f64 / 255.0;
    let ra = sa + ba * (1.0 - sa);
    if ra <= 0.0 {
        *out = [0; 4];
        return;
    }
    for k in 0..3 {
        out[k] = byte((color[k] * sa + base[k] as f64 * ba * (1.0 - sa)) / ra) as u8;
    }
    out[3] = byte(ra * 255.0) as u8;
}

/// `base` moved `cov` of the way to `target`, both as they are (colour and see-through together).
pub fn mix_towards(base: &[u8; 4], target: &[f64; 4], cov: f64, out: &mut [u8; 4]) {
    let k = clamp01(cov);
    let ba = (base[3] as f64 / 255.0) * (1.0 - k);
    let ta = (target[3] / 255.0) * k;
    let ra = ba + ta;
    if ra <= 0.002 {
        *out = [0; 4];
        return;
    }
    for i in 0..3 {
        out[i] = byte((base[i] as f64 * ba + target[i] * ta) / ra) as u8;
    }
    out[3] = byte(ra * 255.0) as u8;
}

/// The centres a dab is laid at when mirror drawing is on: the dab itself and its images across each mirror line.
pub fn mirror_centres(mode: Mirror, ax2: f64, ay2: f64, cx: f64, cy: f64) -> Vec<(f64, f64)> {
    let mut out = vec![(cx, cy)];
    let (mx, my) = (ax2 - cx, ay2 - cy);
    if matches!(mode, Mirror::H | Mirror::Both) {
        out.push((mx, cy));
    }
    if matches!(mode, Mirror::V | Mirror::Both) {
        out.push((cx, my));
    }
    if mode == Mirror::Both {
        out.push((mx, my));
    }
    out
}
