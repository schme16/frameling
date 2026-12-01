//! Reading a zip (a Krita resource bundle and a Procreate brush are one) for a file that cannot be trusted
//! (`src/brushes/import/zip.ts`). Only the plain kind: stored or deflate, no encryption, no zip64. The directory is checked against
//! the real size of the file before anything is used, every name is only ever compared, and each entry is inflated with a ceiling,
//! with a ceiling on all of them together.

use super::inflate::inflate_capped;
use super::types::{R, problem};
use std::cell::Cell;

pub const MAX_ZIP_ENTRIES: usize = 4096;
/// The most one entry may unpack to.
pub const MAX_ENTRY_BYTES: usize = 32 * 1024 * 1024;
/// The most all the entries one file is asked for may unpack to together.
pub const MAX_UNPACKED_TOTAL: usize = 256 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct ZipItem {
    pub name: String,
    pub method: u16,
    /// Where the compressed bytes start, and how many there are.
    pub from: usize,
    pub length: usize,
}

pub struct Zip<'a> {
    bytes: &'a [u8],
    unpacked: Cell<usize>,
    pub items: Vec<ZipItem>,
}

fn clip(s: &str) -> String {
    s.chars().take(60).collect()
}

impl<'a> Zip<'a> {
    /// The entry's bytes, unpacked (counted against the total).
    pub fn read(&self, item: &ZipItem, cap: usize) -> R<Vec<u8>> {
        let raw = &self.bytes[item.from..item.from + item.length];
        let out = if item.method == 0 {
            if raw.len() > cap {
                return problem(format!("\"{}\" in that file is too big to be part of a brush set.", clip(&item.name)));
            }
            raw.to_vec()
        } else {
            inflate_capped(raw, cap, &format!("\"{}\"", clip(&item.name)))?
        };
        self.unpacked.set(self.unpacked.get() + out.len());
        if self.unpacked.get() > MAX_UNPACKED_TOTAL {
            return problem("That file unpacks to far more than a brush set ever holds, so Frameling stopped: it is damaged or made to cause trouble.");
        }
        Ok(out)
    }
}

fn le16(b: &[u8], at: usize) -> usize {
    u16::from_le_bytes([b[at], b[at + 1]]) as usize
}
fn le32(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize
}

/// Walks the directory of a zip. A `BrushProblem` for anything that is not one, or is a kind this does not read.
pub fn open_zip<'a>(bytes: &'a [u8], what: &str) -> R<Zip<'a>> {
    let damaged = || problem(format!("That {what} is damaged: its list of contents does not add up."));
    if bytes.len() < 22 {
        return damaged();
    }
    let mut e: Option<usize> = None;
    let stop = bytes.len().saturating_sub(22 + 65535);
    let mut i = bytes.len() - 22;
    loop {
        if le32(bytes, i) == 0x06054b50 {
            e = Some(i);
            break;
        }
        if i == stop {
            break;
        }
        i -= 1;
    }
    let Some(e) = e else { return damaged() };
    let count = le16(bytes, e + 10);
    let dir_size = le32(bytes, e + 12);
    let dir_at = le32(bytes, e + 16);
    if count == 0xffff || dir_at == 0xffff_ffff {
        return problem(format!("That {what} is a zip64 file, which a brush set never needs, so Frameling doesn't read it."));
    }
    if count > MAX_ZIP_ENTRIES {
        return problem(format!("That {what} lists {count} files, far more than a brush set holds."));
    }
    if dir_at + dir_size > e || dir_at > bytes.len() {
        return damaged();
    }
    let mut items = Vec::new();
    let mut at = dir_at;
    for _ in 0..count {
        if at + 46 > bytes.len() || le32(bytes, at) != 0x02014b50 {
            return damaged();
        }
        let flags = le16(bytes, at + 8);
        let method = le16(bytes, at + 10) as u16;
        let csize = le32(bytes, at + 20);
        let name_len = le16(bytes, at + 28);
        let extra_len = le16(bytes, at + 30);
        let comment_len = le16(bytes, at + 32);
        let local = le32(bytes, at + 42);
        if at + 46 + name_len + extra_len + comment_len > e {
            return damaged();
        }
        let name = String::from_utf8_lossy(&bytes[at + 46..at + 46 + name_len]).to_string();
        at += 46 + name_len + extra_len + comment_len;
        if name.ends_with('/') {
            continue;
        }
        if flags & 1 != 0 {
            return problem(format!("That {what} is locked with a password, so Frameling can't read it."));
        }
        if method != 0 && method != 8 {
            continue;
        }
        if csize == 0xffff_ffff {
            continue;
        }
        if local + 30 > bytes.len() || le32(bytes, local) != 0x04034b50 {
            return damaged();
        }
        let from = local + 30 + le16(bytes, local + 26) + le16(bytes, local + 28);
        if from + csize > bytes.len() {
            return damaged();
        }
        items.push(ZipItem { name, method, from, length: csize });
    }
    Ok(Zip { bytes, unpacked: Cell::new(0), items })
}
