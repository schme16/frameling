//! Colour separation (`src/convert/separate.ts`): which colours stand for a picture, and which one each pixel belongs to. The picking of the
//! colours is the palette quantiser the pixel tools already use; what is added here is giving every pixel to its nearest colour, and putting the
//! colours in a stacking order.

use crate::quantise::{pick_colours, table_of};
use std::collections::HashMap;

/// Alpha at or above this counts as a painted pixel (the same line the quantiser uses).
pub const SOLID: u8 = 128;

pub struct Separated {
    /// Packed 0xRRGGBB, biggest area first (so the biggest is the bottom of a stack).
    pub colours: Vec<u32>,
    /// Per pixel: an index into `colours`, or -1 for a see-through pixel.
    pub index: Vec<i16>,
    /// Pixels each colour holds.
    pub counts: Vec<u32>,
    /// Every colour of the picture is kept exactly as it is (nothing was merged).
    pub exact: bool,
    /// How many different colours the picture had (a count of bins past 65,000, so a very rough figure then).
    pub distinct: usize,
    /// Painted pixels.
    pub solid: usize,
}

/// The colour as #rrggbb.
pub fn hex_of(k: u32) -> String {
    format!("#{:06x}", k & 0xffffff)
}

const WR: i64 = 3;
const WG: i64 = 4;
const WB: i64 = 2;

/// Gives each painted pixel of `pixels` (w x h RGBA) to the nearest of at most `max` colours. With a `mask` (one byte a pixel) only the pixels it
/// marks are looked at. See-through pixels get -1.
pub fn separate_colours(pixels: &[u8], w: usize, h: usize, max: usize, mask: Option<&[u8]>) -> Separated {
    let n = w * h;
    let masked: Vec<u8>;
    let src: &[u8] = match mask {
        Some(m) => {
            let mut c = vec![0u8; n * 4];
            for i in 0..n {
                if m.get(i).copied().unwrap_or(0) == 0 {
                    continue;
                }
                c[i * 4..i * 4 + 4].copy_from_slice(&pixels[i * 4..i * 4 + 4]);
            }
            masked = c;
            &masked
        }
        None => pixels,
    };
    let table = table_of(src);
    let picked = pick_colours(&table, max.max(1));
    let mut index = vec![-1i16; n];
    let mut nearest: HashMap<u32, usize> = HashMap::new();
    let (pr, pg, pb): (Vec<i64>, Vec<i64>, Vec<i64>) = (picked.iter().map(|k| ((k >> 16) & 255) as i64).collect(), picked.iter().map(|k| ((k >> 8) & 255) as i64).collect(), picked.iter().map(|k| (k & 255) as i64).collect());
    let mut counts = vec![0u32; picked.len()];
    let mut solid = 0;
    let exact = picked.len() == table.keys.len() && table.exact;
    for i in 0..n {
        if src[i * 4 + 3] < SOLID {
            continue;
        }
        let k = ((src[i * 4] as u32) << 16) | ((src[i * 4 + 1] as u32) << 8) | src[i * 4 + 2] as u32;
        let c = *nearest.entry(k).or_insert_with(|| {
            let (r, g, b) = (src[i * 4] as i64, src[i * 4 + 1] as i64, src[i * 4 + 2] as i64);
            let mut best = i64::MAX;
            let mut c = 0;
            for j in 0..picked.len() {
                let d = WR * (r - pr[j]).pow(2) + WG * (g - pg[j]).pow(2) + WB * (b - pb[j]).pow(2);
                if d < best {
                    best = d;
                    c = j;
                    if d == 0 {
                        break;
                    }
                }
            }
            c
        });
        index[i] = c as i16;
        counts[c] += 1;
        solid += 1;
    }
    // Biggest first. A colour nobody ended up with is dropped.
    let mut order: Vec<usize> = (0..picked.len()).filter(|&i| counts[i] > 0).collect();
    order.sort_by(|&a, &b| counts[b].cmp(&counts[a]).then(picked[a].cmp(&picked[b])));
    let mut rank = vec![-1i16; picked.len()];
    for (r, &old) in order.iter().enumerate() {
        rank[old] = r as i16;
    }
    for v in index.iter_mut() {
        if *v >= 0 {
            *v = rank[*v as usize];
        }
    }
    Separated { colours: order.iter().map(|&i| picked[i]).collect(), index, counts: order.iter().map(|&i| counts[i]).collect(), exact, distinct: table.keys.len(), solid }
}
