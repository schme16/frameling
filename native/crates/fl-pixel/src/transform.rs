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
