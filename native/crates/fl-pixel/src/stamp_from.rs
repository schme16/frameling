//! A brush picture made from the selected pixels (`pixelStampFrom`, `src/brushes/stamps.ts`): the pixels with something in them, as the
//! small picture a picture tip paints with. Pure.

use crate::mask::{mask_bounds, Mask};
use fl_dab::stamp::{PixelStamp, MAX_STAMP};
use serde_json::{json, Value};

/// Why there is no brush to make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoStamp {
    /// Nothing is drawn in the selection.
    Empty,
    /// It is wider or taller than a brush picture can be.
    Big,
}

fn hex2(v: u8) -> String {
    format!("{v:02x}")
}

/// The selected pixels (the ones with something in them) as a brush picture, and how many colours it has. `pixels` is RGBA, `width` the
/// grid's width. `keep` is whether it paints in its own colours (only when it has more than one).
pub fn pixel_stamp_from(pixels: &[u8], width: usize, mask: &Mask, keep: bool) -> Result<(PixelStamp, usize), NoStamp> {
    let inside: Vec<u8> = (0..mask.bits.len()).map(|i| u8::from(mask.bits[i] != 0 && pixels[i * 4 + 3] > 0)).collect();
    let b = mask_bounds(&Mask { width: mask.width, height: mask.height, bits: inside.clone(), soft: None }).ok_or(NoStamp::Empty)?;
    let (w, h) = ((b.x1 - b.x0 + 1) as usize, (b.y1 - b.y0 + 1) as usize);
    if w > MAX_STAMP || h > MAX_STAMP {
        return Err(NoStamp::Big);
    }
    let mut colours: Vec<String> = Vec::new();
    let mut cells = vec![0u16; w * h];
    for y in 0..h {
        for x in 0..w {
            let i = (b.y0 as usize + y) * width + (b.x0 as usize + x);
            if inside[i] == 0 {
                continue;
            }
            let a = pixels[i * 4 + 3];
            let key = format!("#{}{}{}{}", hex2(pixels[i * 4]), hex2(pixels[i * 4 + 1]), hex2(pixels[i * 4 + 2]), if a < 255 { hex2(a) } else { String::new() });
            let k = match colours.iter().position(|c| *c == key) {
                Some(k) => k + 1,
                None => {
                    colours.push(key);
                    colours.len()
                }
            };
            cells[y * w + x] = k as u16;
        }
    }
    let many = colours.len() > 1;
    let count = colours.len();
    Ok((PixelStamp { w, h, colours, cells, keep: many && keep, soft: false }, count))
}

/// A brush picture as it is saved in a brush: `{ w, h, colours, cells, keep }`.
pub fn stamp_json(st: &PixelStamp) -> Value {
    json!({"w": st.w, "h": st.h, "colours": st.colours, "cells": st.cells, "keep": st.keep})
}
