//! A bitmap tip from a brush file becomes a picture tip, the way a tip made from a selection does (`src/brushes/import/tip.ts`):
//! shrunk to fit the most a picture tip holds, the empty margin trimmed off so "size" means the part you can see, and the colours
//! cut to what a saved brush can keep. A grey tip (only a shape, with shades for how much paint) becomes a soft tip, so its shading
//! stays; a colour tip keeps its own colours.

use super::types::{R, problem};
use fl_dab::js_round;
use fl_dab::stamp::{MAX_STAMP, PixelStamp};
use std::collections::HashMap;

/// Fills `out` with the pixel at x, y as 0 to 255 red, green, blue and see-through.
pub type PixelReader<'a> = dyn FnMut(usize, usize, &mut [f64; 4]) + 'a;

pub struct Tip {
    pub stamp: PixelStamp,
    /// How many pixels across the visible part was in the file, longer side: the brush's size.
    pub size: f64,
    /// The picture was shrunk to fit.
    pub shrunk: bool,
    /// The colours were cut down to fit.
    pub reduced: bool,
}

/// Cells fainter than this (out of 255) count as empty, so a dusting of near-clear pixels doesn't widen the tip.
const FAINT: u8 = 6;

fn hex2(n: f64) -> String {
    format!("{:02x}", n as u32)
}

/// A cell as the typed array of bytes the TypeScript keeps: a value held to a byte the way `Uint8Array` does.
fn byte(v: f64) -> u8 {
    if !v.is_finite() { 0 } else { (v.trunc().rem_euclid(256.0)) as u8 }
}

pub fn tip_from(w: usize, h: usize, read: &mut PixelReader, colour: bool, most: usize) -> R<Tip> {
    if w < 1 || h < 1 {
        return problem("That brush has no picture in it.");
    }
    let longer = w.max(h);
    let f = if longer > most { longer as f64 / most as f64 } else { 1.0 };
    let ow = 1usize.max(most.min(js_round(w as f64 / f) as usize));
    let oh = 1usize.max(most.min(js_round(h as f64 / f) as usize));
    let mut sum = vec![0f64; ow * oh * 4];
    let mut count = vec![0f64; ow * oh];
    let mut px = [0f64; 4];
    for y in 0..h {
        let cy = (oh - 1).min(y * oh / h);
        for x in 0..w {
            let cx = (ow - 1).min(x * ow / w);
            read(x, y, &mut px);
            let i = cy * ow + cx;
            let a = px[3];
            sum[i * 4] += px[0] * a;
            sum[i * 4 + 1] += px[1] * a;
            sum[i * 4 + 2] += px[2] * a;
            sum[i * 4 + 3] += a;
            count[i] += 1.0;
        }
    }
    // One RGBA cell each, average colour weighted by how solid each pixel was.
    let mut cells = vec![0u8; ow * oh * 4];
    for i in 0..ow * oh {
        let a = sum[i * 4 + 3];
        if count[i] == 0.0 || a <= 0.0 {
            continue;
        }
        cells[i * 4] = byte(js_round(sum[i * 4] / a));
        cells[i * 4 + 1] = byte(js_round(sum[i * 4 + 1] / a));
        cells[i * 4 + 2] = byte(js_round(sum[i * 4 + 2] / a));
        cells[i * 4 + 3] = byte(js_round(a / count[i]));
    }
    // Trim the empty margin.
    let (mut x0, mut y0, mut x1, mut y1) = (ow as i64, oh as i64, -1i64, -1i64);
    for y in 0..oh {
        for x in 0..ow {
            if cells[(y * ow + x) * 4 + 3] > FAINT {
                x0 = x0.min(x as i64);
                x1 = x1.max(x as i64);
                y0 = y0.min(y as i64);
                y1 = y1.max(y as i64);
            }
        }
    }
    if x1 < 0 {
        return problem("That brush is empty: there is nothing in its picture to paint with.");
    }
    let (x0, y0) = (x0 as usize, y0 as usize);
    let cw = x1 as usize - x0 + 1;
    let ch = y1 as usize - y0 + 1;
    let size = 1f64.max(js_round(((cw * w) as f64 / ow as f64).max((ch * h) as f64 / oh as f64)));
    let mut colours: Vec<String> = Vec::new();
    let mut out: Vec<u16> = vec![0; cw * ch];
    let mut reduced = false;
    // Colour tips: fewer bits per channel until the colours fit what a saved brush holds (256), as a last resort 2 bits and 4 see-through levels.
    let depths: &[u32] = if colour { &[8, 5, 4, 3, 2] } else { &[0] };
    for &bits in depths {
        let mut index: HashMap<String, usize> = HashMap::new();
        colours.clear();
        let mut over = false;
        'rows: for y in 0..ch {
            for x in 0..cw {
                let k = ((y0 + y) * ow + x0 + x) * 4;
                let a0 = cells[k + 3];
                if a0 <= FAINT {
                    out[y * cw + x] = 0;
                    continue;
                }
                let key = if !colour {
                    // 32 levels of paint is plenty to look smooth, and keeps the saved brush small.
                    let a = 8f64.max(js_round(a0 as f64 / 255.0 * 31.0) * 8.0);
                    format!("#000000{}", hex2(a.min(255.0)))
                } else {
                    let q = |v: u8| -> f64 {
                        if bits >= 8 { v as f64 } else { js_round((v >> (8 - bits)) as f64 * (255.0 / ((1u32 << bits) - 1) as f64)) }
                    };
                    let aq = if bits >= 8 {
                        a0 as f64
                    } else if bits >= 5 {
                        ((a0 >> 3) as f64) * 8.0 + 4.0
                    } else {
                        255f64.min(js_round(a0 as f64 / 85.0) * 85.0)
                    };
                    let a = 8f64.max(255f64.min(aq));
                    format!("#{}{}{}{}", hex2(q(cells[k])), hex2(q(cells[k + 1])), hex2(q(cells[k + 2])), if a < 255.0 { hex2(a) } else { String::new() })
                };
                let n = match index.get(&key) {
                    Some(n) => *n,
                    None => {
                        if colours.len() >= 256 {
                            over = true;
                            break 'rows;
                        }
                        colours.push(key.clone());
                        index.insert(key, colours.len());
                        colours.len()
                    }
                };
                out[y * cw + x] = n as u16;
            }
        }
        if !over {
            reduced = colour && bits < 8;
            break;
        }
        if bits == depths[depths.len() - 1] {
            return problem("That brush has too many colours to keep.");
        }
    }
    let keep = colour && colours.len() > 1;
    let stamp = PixelStamp { w: cw, h: ch, colours, cells: out, keep, soft: !colour };
    Ok(Tip { stamp, size, shrunk: f > 1.0, reduced })
}

/// `tip_from` with the most a picture tip holds (32 across).
pub fn tip_from_default(w: usize, h: usize, read: &mut PixelReader, colour: bool) -> R<Tip> {
    tip_from(w, h, read, colour, MAX_STAMP)
}
