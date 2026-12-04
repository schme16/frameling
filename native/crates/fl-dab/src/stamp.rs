//! A brush picture: the pixels a picture tip paints with (`PixelStamp`, `src/brushes/stamps.ts`).

use crate::packed::unpack_bytes;
use serde_json::Value;

pub const MAX_STAMP: usize = 32;
pub const MAX_SOFT_STAMP: usize = 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct PixelStamp {
    pub w: usize,
    pub h: usize,
    /// `#rrggbb` or `#rrggbbaa`.
    pub colours: Vec<String>,
    /// Row by row, `w * h` long: 0 is clear, any other number is a place in `colours` plus one.
    pub cells: Vec<u16>,
    pub keep: bool,
    pub soft: bool,
}

fn is_colour(c: &str) -> bool {
    let b = c.as_bytes();
    (b.len() == 7 || b.len() == 9) && b[0] == b'#' && b[1..].iter().all(u8::is_ascii_hexdigit)
}

/// A saved brush picture read back, or None when it isn't one (`readPixelStamp`).
pub fn read_pixel_stamp(raw: Option<&Value>) -> Option<PixelStamp> {
    let r = raw?.as_object()?;
    let int = |k: &str| r.get(k).and_then(Value::as_f64).filter(|v| v.fract() == 0.0 && *v >= 1.0).map(|v| v as usize);
    let (w, h) = (int("w")?, int("h")?);
    let soft = r.get("soft").and_then(Value::as_bool) == Some(true);
    let most = if soft { MAX_SOFT_STAMP } else { MAX_STAMP };
    if w > most || h > most {
        return None;
    }
    let colours = r.get("colours")?.as_array()?;
    if colours.len() > 256 || !colours.iter().all(|c| c.as_str().is_some_and(is_colour)) {
        return None;
    }
    let n = colours.len();
    let cells: Vec<f64> = match r.get("cells")? {
        Value::String(s) => {
            if !soft {
                return None;
            }
            unpack_bytes(s, w * h)?.into_iter().map(f64::from).collect()
        }
        Value::Array(a) => a.iter().map(|c| c.as_f64().unwrap_or(f64::NAN)).collect(),
        _ => return None,
    };
    if cells.len() != w * h || !cells.iter().all(|c| c.fract() == 0.0 && *c >= 0.0 && *c <= n as f64) || !cells.iter().any(|c| *c > 0.0) {
        return None;
    }
    Some(PixelStamp {
        w,
        h,
        colours: colours.iter().map(|c| c.as_str().unwrap().to_string()).collect(),
        cells: cells.into_iter().map(|c| c as u16).collect(),
        keep: !soft && r.get("keep").and_then(Value::as_bool) == Some(true),
        soft,
    })
}

/// The colour of a `#rrggbb(aa)` text as r, g, b, a bytes.
pub fn parse_colour(hex: &str) -> [u8; 4] {
    let v = |i: usize| u8::from_str_radix(hex.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
    [v(1), v(3), v(5), if hex.len() > 7 { v(7) } else { 255 }]
}
