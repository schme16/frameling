//! Bytes saved as text: plain base 64, or packed (`"z1:"` and then deflated bytes in base 64), as a brush's soft tips and
//! texture pictures are (`src/dab/texturePicture.ts`). Reading only: a brush file made here is the TypeScript's to write for now.

use std::io::Read;

/// What a packed list of bytes starts with when it is saved.
pub const PACKED: &str = "z1:";

fn b64_length(bytes: usize) -> usize {
    4 * bytes.div_ceil(3)
}

fn is_b64(s: &str) -> bool {
    // /^[A-Za-z0-9+/]*={0,2}$/
    let body = s.trim_end_matches('=');
    s.len() - body.len() <= 2 && body.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
}

/// `atob`: None when the text is not valid base 64.
pub fn atob(s: &str) -> Option<Vec<u8>> {
    let s = s.trim_end_matches('=');
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    if s.len() % 4 == 1 {
        return None;
    }
    Some(out)
}

/// `length` bytes from a packed string, or None when it is not one, is not exactly that long or is made up.
pub fn unpack_bytes(text: &str, length: usize) -> Option<Vec<u8>> {
    let b64 = text.strip_prefix(PACKED)?;
    if b64.len() > b64_length(length + 64) || !is_b64(b64) {
        return None;
    }
    let bytes = atob(b64)?;
    let mut out = Vec::with_capacity(length + 1);
    flate2::read::DeflateDecoder::new(&bytes[..]).take(length as u64 + 1).read_to_end(&mut out).ok()?;
    (out.len() == length).then_some(out)
}

/// The bytes in a picture's text (plain base 64 or packed), or None when it is neither or is not exactly `length` bytes.
pub fn decode_bytes(data: &str, length: usize) -> Option<Vec<u8>> {
    if data.starts_with(PACKED) {
        return unpack_bytes(data, length);
    }
    if data.len() != b64_length(length) || !is_b64(data) {
        return None;
    }
    let out = atob(data)?;
    (out.len() == length).then_some(out)
}
