//! Windows bitmaps (.bmp): 1, 4, 8, 16, 24 and 32 bit, palette or direct colour, bottom-up or top-down, with the run length packings and
//! the colour masks, and a PNG or JPEG kept inside. Today the page's own decoder reads them; this gives the same pixels.

use crate::common::{Problem, Res};

fn bad() -> Problem {
    Problem::new("Frameling could not read that picture. It may be damaged, or not a picture.")
}

pub fn is_bmp(b: &[u8]) -> bool {
    b.len() > 26 && b[0] == b'B' && b[1] == b'M'
}

fn u16le(b: &[u8], i: usize) -> Option<u32> {
    b.get(i..i + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as u32)
}
fn u32le(b: &[u8], i: usize) -> Option<u32> {
    b.get(i..i + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}
fn i32le(b: &[u8], i: usize) -> Option<i32> {
    u32le(b, i).map(|v| v as i32)
}

/// A colour mask: where its bits sit and how many there are.
#[derive(Clone, Copy)]
struct Mask {
    shift: u32,
    bits: u32,
    on: bool,
}

fn mask_of(m: u32) -> Mask {
    if m == 0 {
        return Mask { shift: 0, bits: 0, on: false };
    }
    let shift = m.trailing_zeros();
    Mask { shift, bits: (m >> shift).trailing_ones(), on: true }
}

/// A channel value scaled to 0..255.
fn scaled(v: u32, m: Mask) -> u8 {
    if !m.on || m.bits == 0 {
        return 255;
    }
    let max = (1u64 << m.bits) - 1;
    let val = ((v >> m.shift) as u64) & max;
    ((val * 255 + max / 2) / max) as u8
}

/// Reads a bitmap into RGBA, straight alpha: (width, height, pixels).
pub fn decode_bmp(b: &[u8]) -> Res<(usize, usize, Vec<u8>)> {
    if !is_bmp(b) {
        return Err(bad());
    }
    let data_at = u32le(b, 10).ok_or_else(bad)? as usize;
    let hsize = u32le(b, 14).ok_or_else(bad)? as usize;
    let (w, h_signed, bpp, comp, colours_used) = if hsize == 12 {
        (u16le(b, 18).ok_or_else(bad)? as i64, u16le(b, 20).ok_or_else(bad)? as i64, u16le(b, 24).ok_or_else(bad)?, 0u32, 0u32)
    } else if hsize >= 40 {
        (i32le(b, 18).ok_or_else(bad)? as i64, i32le(b, 22).ok_or_else(bad)? as i64, u16le(b, 28).ok_or_else(bad)?, u32le(b, 30).ok_or_else(bad)?, u32le(b, 46).ok_or_else(bad)?)
    } else {
        return Err(bad());
    };
    let top_down = h_signed < 0;
    let (w, h) = (w, h_signed.abs());
    if w < 1 || h < 1 || w > 16384 || h > 16384 || w * h > 120_000_000 {
        return Err(bad());
    }
    let (w, h) = (w as usize, h as usize);
    // A picture kept whole inside.
    if comp == 4 || comp == 5 {
        let inner = b.get(data_at..).ok_or_else(bad)?;
        let p = crate::picture::decode_picture(inner)?;
        let px = p.frames.into_iter().next().map(|f| f.pixels).ok_or_else(bad)?;
        return Ok((p.width, p.height, px));
    }
    // Colour masks: in the header of the newer kinds, right after it in the 40 byte one.
    let mut masks = [0u32; 4];
    if comp == 3 || comp == 6 {
        let count = if comp == 6 || hsize >= 56 { 4 } else { 3 };
        for (k, m) in masks.iter_mut().enumerate().take(count) {
            *m = u32le(b, 54 + k * 4).ok_or_else(bad)?;
        }
    } else if bpp == 16 {
        masks = [0x7c00, 0x03e0, 0x001f, 0];
    } else if bpp == 32 {
        masks = [0x00ff0000, 0x0000ff00, 0x000000ff, 0xff000000];
    }
    // The palette.
    let entry = if hsize == 12 { 3 } else { 4 };
    let n_pal = if bpp <= 8 { if colours_used > 0 { colours_used as usize } else { 1usize << bpp } } else { 0 }.min(256);
    let pal_at = 14 + hsize + if hsize == 40 && (comp == 3 || comp == 6) { if comp == 6 { 16 } else { 12 } } else { 0 };
    let mut palette: Vec<[u8; 4]> = Vec::with_capacity(n_pal);
    for i in 0..n_pal {
        let o = pal_at + i * entry;
        match b.get(o..o + 3) {
            Some(c) => palette.push([c[2], c[1], c[0], 255]),
            None => palette.push([0, 0, 0, 255]),
        }
    }
    let mut out = vec![0u8; w * h * 4];
    let put_row = |_out: &mut [u8], y: usize| -> usize { (if top_down { y } else { h - 1 - y }) * w * 4 };
    let src = b.get(data_at..).ok_or_else(bad)?;
    match (bpp, comp) {
        (1 | 4 | 8, 0) => {
            let stride = ((w * bpp as usize).div_ceil(32)) * 4;
            for y in 0..h {
                let row = src.get(y * stride..(y + 1) * stride).ok_or_else(bad)?;
                let base = put_row(&mut out, y);
                for x in 0..w {
                    let idx = match bpp {
                        8 => row[x] as usize,
                        4 => ((row[x / 2] >> (if x % 2 == 0 { 4 } else { 0 })) & 15) as usize,
                        _ => ((row[x / 8] >> (7 - x % 8)) & 1) as usize,
                    };
                    let c = palette.get(idx).copied().unwrap_or([0, 0, 0, 255]);
                    out[base + x * 4..base + x * 4 + 4].copy_from_slice(&c);
                }
            }
        }
        (8, 1) | (4, 2) => {
            // Run length: pairs of (count, value), with escapes for the end of a line, the end of the picture, a jump and runs of literals.
            let (mut x, mut y, mut i) = (0usize, 0usize, 0usize);
            // Places the run's pictures never touch stay clear.
            let set = |out: &mut [u8], x: usize, y: usize, idx: usize| {
                if x < w && y < h {
                    let base = put_row(out, y) + x * 4;
                    out[base..base + 4].copy_from_slice(&palette.get(idx).copied().unwrap_or([0, 0, 0, 255]));
                }
            };
            // The picture starts clear, not black: whatever a jump skips is see-through.
            while i + 1 < src.len() && y < h {
                let (n, v) = (src[i] as usize, src[i + 1] as usize);
                i += 2;
                if n > 0 {
                    for k in 0..n {
                        let idx = if bpp == 8 { v } else if k % 2 == 0 { v >> 4 } else { v & 15 };
                        set(&mut out, x, y, idx);
                        x += 1;
                    }
                } else {
                    match v {
                        0 => {
                            x = 0;
                            y += 1;
                        }
                        1 => break,
                        2 => {
                            let (dx, dy) = (*src.get(i).ok_or_else(bad)? as usize, *src.get(i + 1).ok_or_else(bad)? as usize);
                            i += 2;
                            x += dx;
                            y += dy;
                        }
                        count => {
                            let bytes = if bpp == 8 { count } else { count.div_ceil(2) };
                            let lit = src.get(i..i + bytes).ok_or_else(bad)?;
                            for k in 0..count {
                                let idx = if bpp == 8 { lit[k] as usize } else if k % 2 == 0 { (lit[k / 2] >> 4) as usize } else { (lit[k / 2] & 15) as usize };
                                set(&mut out, x, y, idx);
                                x += 1;
                            }
                            i += bytes + (bytes % 2);
                        }
                    }
                }
            }
        }
        (24, 0) => {
            let stride = ((w * 24).div_ceil(32)) * 4;
            for y in 0..h {
                let row = src.get(y * stride..(y + 1) * stride).ok_or_else(bad)?;
                let base = put_row(&mut out, y);
                for x in 0..w {
                    out[base + x * 4..base + x * 4 + 4].copy_from_slice(&[row[x * 3 + 2], row[x * 3 + 1], row[x * 3], 255]);
                }
            }
        }
        (16 | 32, 0 | 3 | 6) => {
            let bytes = bpp as usize / 8;
            let stride = ((w * bpp as usize).div_ceil(32)) * 4;
            let (mr, mg, mb, ma) = (mask_of(masks[0]), mask_of(masks[1]), mask_of(masks[2]), mask_of(masks[3]));
            let mut any_alpha = false;
            for y in 0..h {
                let row = src.get(y * stride..(y + 1) * stride).ok_or_else(bad)?;
                let base = put_row(&mut out, y);
                for x in 0..w {
                    let v = if bytes == 2 { u16::from_le_bytes([row[x * 2], row[x * 2 + 1]]) as u32 } else { u32::from_le_bytes([row[x * 4], row[x * 4 + 1], row[x * 4 + 2], row[x * 4 + 3]]) };
                    let a = scaled(v, ma);
                    any_alpha |= a != 0;
                    out[base + x * 4..base + x * 4 + 4].copy_from_slice(&[scaled(v, mr), scaled(v, mg), scaled(v, mb), a]);
                }
            }
            // A bitmap that spends the fourth byte on nothing (all zero) is a picture with no see-through.
            if ma.on && !any_alpha {
                for px in out.chunks_exact_mut(4) {
                    px[3] = 255;
                }
            }
        }
        _ => return Err(bad()),
    }
    Ok((w, h, out))
}
