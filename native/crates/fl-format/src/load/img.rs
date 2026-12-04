//! Pixel pictures: PNG to RGBA, and cutting a drawing down to its painted part (`src/io/png.ts`, `src/core/pixelBounds.ts`).

use png::{ColorType, Decoder, Limits, Transformations};
use std::io::Cursor;

pub struct Raw {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Decodes any 8 or 16 bit PNG (grey, grey and alpha, palette, RGB, RGBA) to 8 bit RGBA. Err for anything damaged.
pub fn decode_png(bytes: &[u8]) -> Result<Raw, ()> {
    let mut dec = Decoder::new_with_limits(Cursor::new(bytes), Limits { bytes: 1 << 31 });
    dec.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    let mut reader = dec.read_info().map_err(|_| ())?;
    let (w, h) = {
        let i = reader.info();
        (i.width, i.height)
    };
    if w < 1 || h < 1 || (w as u64) * (h as u64) > 1 << 28 {
        return Err(());
    }
    let mut buf = vec![0u8; reader.output_buffer_size().ok_or(())?];
    let frame = reader.next_frame(&mut buf).map_err(|_| ())?;
    let src = &buf[..frame.buffer_size()];
    let count = (w as usize) * (h as usize);
    let mut out = vec![255u8; count * 4];
    match frame.color_type {
        ColorType::Rgba => out.copy_from_slice(src),
        ColorType::Rgb => {
            for i in 0..count {
                out[i * 4..i * 4 + 3].copy_from_slice(&src[i * 3..i * 3 + 3]);
            }
        }
        ColorType::Grayscale => {
            for i in 0..count {
                let g = src[i];
                out[i * 4] = g;
                out[i * 4 + 1] = g;
                out[i * 4 + 2] = g;
            }
        }
        ColorType::GrayscaleAlpha => {
            for i in 0..count {
                let g = src[i * 2];
                out[i * 4] = g;
                out[i * 4 + 1] = g;
                out[i * 4 + 2] = g;
                out[i * 4 + 3] = src[i * 2 + 1];
            }
        }
        ColorType::Indexed => return Err(()),
    }
    Ok(Raw { width: w, height: h, pixels: out })
}

/// The smallest block holding every pixel that is not fully see-through: (x, y, width, height) inside the picture, or None when
/// every pixel is see-through.
pub fn painted_bounds(pixels: &[u8], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, -1i64, -1i64);
    for y in 0..h {
        let row = y * w;
        let first = (0..w).find(|&x| pixels[(row + x) * 4 + 3] != 0);
        let Some(first) = first else { continue };
        let last = (first..w).rev().find(|&x| pixels[(row + x) * 4 + 3] != 0).unwrap_or(first);
        x0 = x0.min(first);
        x1 = x1.max(last as i64);
        if y0 == h {
            y0 = y;
        }
        y1 = y as i64;
    }
    if x1 < 0 {
        return None;
    }
    Some((x0, y0, (x1 as usize) - x0 + 1, (y1 as usize) - y0 + 1))
}

/// `bounds` of `pixels` (a picture `w` wide) cut out, as a new block.
pub fn crop_pixels(pixels: &[u8], w: usize, (x0, y0, bw, bh): (usize, usize, usize, usize)) -> Vec<u8> {
    let mut out = Vec::with_capacity(bw * bh * 4);
    for y in 0..bh {
        let a = ((y0 + y) * w + x0) * 4;
        out.extend_from_slice(&pixels[a..a + bw * 4]);
    }
    out
}

/// The smallest block holding every pixel that is not fully see-through: (x, y, w, h, pixels), placed at (ox, oy).
/// A blank picture gives 0 x 0 at 0, 0.
pub fn trim_pixels(pixels: &[u8], w: usize, h: usize, ox: i64, oy: i64) -> (i64, i64, usize, usize, Vec<u8>) {
    let Some(b) = painted_bounds(pixels, w, h) else { return (0, 0, 0, 0, Vec::new()) };
    if b.2 == w && b.3 == h {
        return (ox, oy, w, h, pixels.to_vec());
    }
    (ox + b.0 as i64, oy + b.1 as i64, b.2, b.3, crop_pixels(pixels, w, b))
}
