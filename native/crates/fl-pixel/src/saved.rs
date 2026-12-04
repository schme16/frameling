//! Saved selections of pixels (`src/select/saved.ts`): a pixel selection kept as runs of cover (a run is a value 0 to 255 and how many
//! pixels in a row have it), so a feathered edge comes back feathered and a big plain selection stays small. The text is the runs in
//! base64, the same as today's, so a file saved by either opens in both. Pure.

use crate::mask::{cover_of, from_cover, mask_count, Mask};
use serde_json::{json, Value};

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn to_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(DIGITS[(n >> 18) as usize & 63] as char);
        out.push(DIGITS[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { DIGITS[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { DIGITS[n as usize & 63] as char } else { '=' });
    }
    out
}

/// What `atob` accepts: whitespace is ignored, the padding may be left off, and nothing else is allowed.
fn from_base64(text: &str) -> Option<Vec<u8>> {
    let mut vals: Vec<u8> = Vec::with_capacity(text.len());
    let mut pad = 0;
    for b in text.bytes() {
        match b {
            b' ' | b'\t' | b'\n' | 0x0c | b'\r' => {}
            b'=' => pad += 1,
            _ if pad > 0 => return None,
            _ => vals.push(DIGITS.iter().position(|d| *d == b)? as u8),
        }
    }
    if pad > 2 || (pad > 0 && (vals.len() + pad) % 4 != 0) || vals.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(vals.len() * 3 / 4);
    for c in vals.chunks(4) {
        let n = c.iter().enumerate().fold(0u32, |a, (i, v)| a | (*v as u32) << (18 - 6 * i));
        out.push((n >> 16) as u8);
        if c.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if c.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

/// Cover as runs: for each run a value byte, then its length in 7 bit pieces (the top bit says another piece follows).
pub fn encode_cover(cover: &[u8]) -> String {
    let mut bytes: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < cover.len() {
        let v = cover[i];
        let mut n = 1;
        while i + n < cover.len() && cover[i + n] == v {
            n += 1;
        }
        bytes.push(v);
        let mut left = n;
        loop {
            let piece = (left & 0x7f) as u8;
            left >>= 7;
            bytes.push(if left > 0 { piece | 0x80 } else { piece });
            if left == 0 {
                break;
            }
        }
        i += n;
    }
    to_base64(&bytes)
}

/// The cover a text holds, or None when it is not `size` pixels' worth of runs.
pub fn decode_cover(text: &str, size: usize) -> Option<Vec<u8>> {
    let bytes = from_base64(text)?;
    let mut out = vec![0u8; size];
    let (mut at, mut i) = (0usize, 0usize);
    while i < bytes.len() {
        let v = bytes[i];
        i += 1;
        let (mut n, mut shift) = (0u64, 0u32);
        loop {
            if i >= bytes.len() || shift > 28 {
                return None;
            }
            let b = bytes[i];
            i += 1;
            n += ((b & 0x7f) as u64) << shift;
            shift += 7;
            if b & 0x80 == 0 {
                break;
            }
        }
        if n < 1 || at as u64 + n > size as u64 {
            return None;
        }
        if v != 0 {
            out[at..at + n as usize].fill(v);
        }
        at += n as usize;
    }
    (at == size).then_some(out)
}

/// The most a name can be.
pub const MAX_NAME: usize = 60;

/// A name with its spaces tidied and kept short.
pub fn clean_name(name: &str) -> String {
    let units: Vec<u16> = name.split_whitespace().collect::<Vec<_>>().join(" ").encode_utf16().take(MAX_NAME).collect();
    String::from_utf16_lossy(&units)
}

/// A pixel selection ready to keep, as it goes in the file.
pub fn save_pixels(id: &str, name: &str, m: &Mask) -> Value {
    json!({"id": id, "name": clean_name(name), "kind": "pixels", "width": m.width, "height": m.height, "cover": encode_cover(&cover_of(m))})
}

/// The mask a saved pixel selection holds, or None for a shape one or one that can't be read.
pub fn mask_of(entry: &Value) -> Option<Mask> {
    if entry.get("kind").and_then(Value::as_str) != Some("pixels") {
        return None;
    }
    let (w, h) = (entry.get("width")?.as_u64()? as usize, entry.get("height")?.as_u64()? as usize);
    let cover = decode_cover(entry.get("cover")?.as_str()?, w * h)?;
    Some(from_cover(w, h, cover))
}

/// A short line saying what a saved selection holds, for the list.
pub fn describe_pixels(entry: &Value) -> String {
    let Some(m) = mask_of(entry) else { return "Pixels (could not be read)".into() };
    let n = mask_count(&m);
    format!("{n} pixel{}{}", if n == 1 { "" } else { "s" }, if m.soft.is_some() { ", soft edge" } else { "" })
}
