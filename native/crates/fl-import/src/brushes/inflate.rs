//! Inflating with a ceiling (`src/brushes/import/inflate.ts`). A deflate stream can say "a billion zeros" in a few kilobytes, and a
//! brush file that is a zip or a PNG is exactly where somebody would hide that. Output is counted as it comes, so the work stops as
//! soon as it passes what the caller allows, never after the memory is already spent.

use super::types::{R, problem};
use std::io::Read;

fn run(mut src: impl Read, cap: usize, what: &str) -> R<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        match src.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if out.len() + n > cap {
                    return problem(format!("Part of that file ({what}) unpacks to far more than a brush file ever holds, so Frameling stopped: it is damaged or made to cause trouble."));
                }
                out.extend_from_slice(&buf[..n]);
            }
            Err(_) => return problem(format!("Part of that file ({what}) is damaged, so it can't be unpacked.")),
        }
    }
    Ok(out)
}

/// Raw deflate (what a zip entry holds), at most `cap` bytes out.
pub fn inflate_capped(data: &[u8], cap: usize, what: &str) -> R<Vec<u8>> {
    run(flate2::read::DeflateDecoder::new(data), cap, what)
}

/// A zlib stream (what a PNG text chunk holds), at most `cap` bytes out.
pub fn unzlib_capped(data: &[u8], cap: usize, what: &str) -> R<Vec<u8>> {
    run(flate2::read::ZlibDecoder::new(data), cap, what)
}
