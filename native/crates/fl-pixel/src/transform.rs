//! Whole-drawing pixel operations: flip and the selection's version of them (`src/pixel/transform.ts`, `src/select/ops.ts`). Each takes RGBA
//! bytes and returns a new array the same size. Pure.

use crate::mask::{clear_pixels, extract_pixels, mask_bounds, mask_from_alpha, mask_to_image, overlay_pixels, Box4, Mask};

/// The box round every pixel that isn't clear, or none when the drawing is empty. Inclusive.
pub fn content_bounds(pixels: &[u8], w: usize, h: usize) -> Option<Box4> {
    let (mut x0, mut y0, mut x1, mut y1) = (w as i64, h as i64, -1i64, -1i64);
    for y in 0..h {
        for x in 0..w {
            if pixels[(y * w + x) * 4 + 3] == 0 {
                continue;
            }
            x0 = x0.min(x as i64);
            x1 = x1.max(x as i64);
            y0 = y0.min(y as i64);
            y1 = y as i64;
        }
    }
    (x1 >= 0).then_some(Box4 { x0, y0, x1, y1 })
}

/// What to flip around: the drawing's own content, or a box (a selection's).
pub enum Around {
    Content,
    Box(Box4),
}

fn px(p: &[u8], i: usize) -> [u8; 4] {
    [p[i * 4], p[i * 4 + 1], p[i * 4 + 2], p[i * 4 + 3]]
}

/// Mirror left to right, around the middle of what's drawn (so a sprite stays where it is).
pub fn flip_h(pixels: &[u8], w: usize, h: usize, around: Around) -> Vec<u8> {
    let b = match around {
        Around::Box(b) => Some(b),
        Around::Content => content_bounds(pixels, w, h),
    };
    let sum = b.map(|b| b.x0 + b.x1).unwrap_or(w as i64 - 1);
    let mut out = vec![0u8; pixels.len()];
    for y in 0..h {
        for x in 0..w {
            let v = px(pixels, y * w + x);
            if v == [0; 4] {
                continue;
            }
            let nx = sum - x as i64;
            if nx >= 0 && nx < w as i64 {
                out[(y * w + nx as usize) * 4..(y * w + nx as usize) * 4 + 4].copy_from_slice(&v);
            }
        }
    }
    out
}

/// Mirror top to bottom, around the middle of what's drawn.
pub fn flip_v(pixels: &[u8], w: usize, h: usize, around: Around) -> Vec<u8> {
    let b = match around {
        Around::Box(b) => Some(b),
        Around::Content => content_bounds(pixels, w, h),
    };
    let sum = b.map(|b| b.y0 + b.y1).unwrap_or(h as i64 - 1);
    let mut out = vec![0u8; pixels.len()];
    for y in 0..h {
        let ny = sum - y as i64;
        if ny < 0 || ny >= h as i64 {
            continue;
        }
        for x in 0..w {
            let v = px(pixels, y * w + x);
            if v == [0; 4] {
                continue;
            }
            out[(ny as usize * w + x) * 4..(ny as usize * w + x) * 4 + 4].copy_from_slice(&v);
        }
    }
    out
}

/// A flip of just the selected pixels: they are lifted out, flipped around the middle of the selection and put back, and the selection turns
/// with them (`applyInSelection`, kind `transform`). None when nothing is selected.
pub fn flip_in_selection(pixels: &[u8], m: &Mask, horizontal: bool) -> Option<(Vec<u8>, Mask)> {
    let (w, h) = (m.width, m.height);
    let b = mask_bounds(m)?;
    let lifted = extract_pixels(pixels, m);
    let op = |p: &[u8]| if horizontal { flip_h(p, w, h, Around::Box(b)) } else { flip_v(p, w, h, Around::Box(b)) };
    let turned = op(&lifted);
    let mask = mask_from_alpha(&op(&mask_to_image(m)), w, h);
    Some((overlay_pixels(&clear_pixels(pixels, m), &turned, w, h, 0, 0), mask))
}

fn px_u32(p: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([p[i * 4], p[i * 4 + 1], p[i * 4 + 2], p[i * 4 + 3]])
}

fn put_u32(p: &mut [u8], i: usize, v: u32) {
    p[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
}

/// Turns by a multiple of 90 degrees (clockwise), exactly, around the middle of what's drawn (or of a box). Pixels that would land off the
/// canvas are dropped (`rotateQuarter`).
pub fn rotate_quarter(pixels: &[u8], w: usize, h: usize, turns: i64, around: Around) -> Vec<u8> {
    let t = turns.rem_euclid(4);
    if t == 0 {
        return pixels.to_vec();
    }
    let b = match around {
        Around::Box(b) => Some(b),
        Around::Content => content_bounds(pixels, w, h),
    };
    let Some(b) = b else { return pixels.to_vec() };
    // Twice the centre, so odd and even sizes both turn on the pixel grid.
    let (cx2, cy2) = (b.x0 + b.x1, b.y0 + b.y1);
    let mut out = vec![0u8; pixels.len()];
    for y in b.y0..=b.y1 {
        for x in b.x0..=b.x1 {
            let v = px_u32(pixels, y as usize * w + x as usize);
            if v == 0 {
                continue;
            }
            let (dx2, dy2) = (2 * x - cx2, 2 * y - cy2);
            let (nx2, ny2) = match t {
                1 => (-dy2, dx2),
                2 => (-dx2, -dy2),
                _ => (dy2, -dx2),
            };
            let (nx, ny) = ((nx2 + cx2).div_euclid(2), (ny2 + cy2).div_euclid(2));
            if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                put_u32(&mut out, ny as usize * w + nx as usize, v);
            }
        }
    }
    out
}

/// Scale2x (EPX): doubles the size, rounding off diagonal steps instead of making blocks (`scale2x`).
pub fn scale2x(src: &[u32], w: usize, h: usize) -> Vec<u32> {
    let ww = w * 2;
    let mut out = vec![0u32; ww * h * 2];
    for y in 0..h {
        for x in 0..w {
            let p = src[y * w + x];
            let a = if y > 0 { src[(y - 1) * w + x] } else { p };
            let b = if x + 1 < w { src[y * w + x + 1] } else { p };
            let c = if x > 0 { src[y * w + x - 1] } else { p };
            let d = if y + 1 < h { src[(y + 1) * w + x] } else { p };
            let (mut e0, mut e1, mut e2, mut e3) = (p, p, p, p);
            if c == a && c != d && a != b {
                e0 = a;
            }
            if a == b && a != c && b != d {
                e1 = b;
            }
            if d == c && d != b && c != a {
                e2 = c;
            }
            if b == d && b != a && d != c {
                e3 = d;
            }
            let o = y * 2 * ww + x * 2;
            out[o] = e0;
            out[o + 1] = e1;
            out[o + ww] = e2;
            out[o + ww + 1] = e3;
        }
    }
    out
}

/// Turns by any angle (degrees, clockwise) around the middle of what's drawn without smudging: the art is blown up 8x with Scale2x three
/// times, then each pixel picks the one colour under its centre. The canvas size stays; what turns off the edge is dropped (`rotateSmooth`).
pub fn rotate_smooth(pixels: &[u8], w: usize, h: usize, degrees: f64, around: Around) -> Vec<u8> {
    let deg = degrees.rem_euclid(360.0);
    if deg % 90.0 == 0.0 {
        return rotate_quarter(pixels, w, h, (deg / 90.0) as i64, around);
    }
    let b = match around {
        Around::Box(b) => Some(b),
        Around::Content => content_bounds(pixels, w, h),
    };
    let Some(b) = b else { return pixels.to_vec() };
    // The content plus a margin, so the blow-up stays small on a big canvas with a small sprite.
    let bx = (b.x0 - 1).max(0);
    let by = (b.y0 - 1).max(0);
    let bw = ((w as i64 - 1).min(b.x1 + 1) - bx + 1) as usize;
    let bh = ((h as i64 - 1).min(b.y1 + 1) - by + 1) as usize;
    let mut cur: Vec<u32> = Vec::with_capacity(bw * bh);
    for y in 0..bh {
        for x in 0..bw {
            cur.push(px_u32(pixels, (by as usize + y) * w + bx as usize + x));
        }
    }
    const S: f64 = 8.0;
    let (mut cw, mut ch) = (bw, bh);
    for _ in 0..3 {
        cur = scale2x(&cur, cw, ch);
        cw *= 2;
        ch *= 2;
    }
    let rad = deg * std::f64::consts::PI / 180.0;
    let (cos, sin) = (rad.cos(), rad.sin());
    let (cx, cy) = ((b.x0 + b.x1 + 1) as f64 / 2.0, (b.y0 + b.y1 + 1) as f64 / 2.0);
    let mut out = vec![0u8; pixels.len()];
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
            let (sx, sy) = (cos * dx + sin * dy + cx, -sin * dx + cos * dy + cy);
            let (ux, uy) = (((sx - bx as f64) * S).floor(), ((sy - by as f64) * S).floor());
            if ux < 0.0 || uy < 0.0 || ux >= cw as f64 || uy >= ch as f64 {
                continue;
            }
            let v = cur[uy as usize * cw + ux as usize];
            if v != 0 {
                put_u32(&mut out, y * w + x, v);
            }
        }
    }
    out
}

/// Which side of the art an outline goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineWhere {
    Outside,
    Inside,
}

/// Adds an outline in `color` round everything drawn. Outside paints the clear pixels touching the art; inside repaints the art's own edge
/// pixels. `corners` also counts diagonal neighbours. Gives the new pixels and how many changed (`outline`).
pub fn outline(pixels: &[u8], w: usize, h: usize, color: [u8; 4], at: OutlineWhere, corners: bool) -> (Vec<u8>, usize) {
    let mut out = pixels.to_vec();
    let solid = |x: i64, y: i64| x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && pixels[(y as usize * w + x as usize) * 4 + 3] != 0;
    let want = at == OutlineWhere::Outside;
    let mut changed = 0;
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            let me = solid(x, y);
            if if want { me } else { !me } {
                continue;
            }
            let mut touch = solid(x - 1, y) == want || solid(x + 1, y) == want || solid(x, y - 1) == want || solid(x, y + 1) == want;
            if !touch && corners {
                touch = solid(x - 1, y - 1) == want || solid(x + 1, y - 1) == want || solid(x - 1, y + 1) == want || solid(x + 1, y + 1) == want;
            }
            if !touch {
                continue;
            }
            let i = (y as usize * w + x as usize) * 4;
            if out[i..i + 4] == color {
                continue;
            }
            out[i..i + 4].copy_from_slice(&color);
            changed += 1;
        }
    }
    (out, changed)
}

/// How a pixel operation meets a selection (`SelectionKind`): `Clip` does it to the whole drawing and keeps the result inside the selection;
/// `Transform` lifts the selected pixels out, does it around the selection's box and puts them back; `Outline` draws round the selected art.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionKind {
    Clip,
    Transform,
    Outline,
}

/// What a selection-aware pixel operation made: the pixels, and the selection after it (it turns with the pixels).
pub struct Applied {
    pub pixels: Vec<u8>,
    pub mask: Mask,
}

/// `applyInSelection`: `op` gets the pixels and, for `Transform`, the selection's box to turn around.
pub fn apply_in_selection(pixels: &[u8], m: &Mask, kind: SelectionKind, op: &dyn Fn(&[u8], Option<Box4>) -> Option<Vec<u8>>) -> Option<Applied> {
    let (w, h) = (m.width, m.height);
    match kind {
        SelectionKind::Clip => {
            let out = op(pixels, None)?;
            Some(Applied { pixels: crate::mask::clip_to_mask(pixels, &out, m), mask: m.clone() })
        }
        SelectionKind::Outline => {
            mask_bounds(m)?;
            let lifted = extract_pixels(pixels, m);
            let out = op(&lifted, None)?;
            let mut res = pixels.to_vec();
            for i in 0..m.bits.len() {
                let j = i * 4;
                if m.bits[i] == 0 && pixels[j + 3] != 0 {
                    continue;
                }
                if out[j..j + 4] == lifted[j..j + 4] {
                    continue;
                }
                res[j..j + 4].copy_from_slice(&out[j..j + 4]);
            }
            Some(Applied { pixels: res, mask: m.clone() })
        }
        SelectionKind::Transform => {
            let b = mask_bounds(m)?;
            let lifted = extract_pixels(pixels, m);
            let turned = op(&lifted, Some(b))?;
            let mask = match op(&mask_to_image(m), Some(b)) {
                Some(tm) => mask_from_alpha(&tm, w, h),
                None => m.clone(),
            };
            Some(Applied { pixels: overlay_pixels(&clear_pixels(pixels, m), &turned, w, h, 0, 0), mask })
        }
    }
}
