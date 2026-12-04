//! Zstandard tiles from a file somebody else made (`src/import/layered/zstdSafe.ts`). A decoder trusts the sizes a frame declares and will
//! allocate whatever they say, so the frame header and block list are checked here first: one frame only, a window that is small, a size
//! (declared, or counted from the blocks when the writer left it out, as streaming writers do) that is small, and nothing after the end.

use std::io::Read;

const MAGIC: u32 = 0xfd2fb528;
/// The largest window a tile may ask the decoder to hold. A real tile is a few hundred kilobytes.
const MAX_WINDOW: f64 = 16.0 * 1024.0 * 1024.0;
const MAX_BLOCK: usize = 128 * 1024;

/// A few words about what is wrong with a tile.
#[derive(Debug, Clone, PartialEq)]
pub struct ZstdProblem(pub &'static str);

fn p<T>(s: &'static str) -> Result<T, ZstdProblem> {
    Err(ZstdProblem(s))
}

fn u32le(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// What the frame header says about the frame (`size` is None when it doesn't say), and where the frame ends. Fails when it is not one clean
/// frame, or could give more than `max` bytes (plus the slack of one block).
pub fn check_frame(b: &[u8], max: f64) -> Result<(Option<f64>, usize), ZstdProblem> {
    if b.len() < 9 || u32le(b, 0) != MAGIC {
        return p("not a zstandard frame");
    }
    let flag = b[4];
    if flag & 8 != 0 {
        return p("a reserved bit is set");
    }
    let single = (flag >> 5) & 1;
    let checksum = (flag >> 2) & 1;
    let dict_bytes = [0, 1, 2, 4][(flag & 3) as usize];
    let fcs = flag >> 6;
    let mut at = 5usize;
    let mut window = 0.0f64;
    if single == 0 {
        let d = b[at];
        at += 1;
        let base = 2f64.powi(10 + (d >> 3) as i32);
        window = base + (base / 8.0) * (d & 7) as f64;
    }
    if dict_bytes != 0 {
        return p("it needs a dictionary");
    }
    let fs_bytes = if fcs == 0 { single as usize } else { 1usize << fcs };
    if at + fs_bytes > b.len() {
        return p("it stops short");
    }
    let mut size: Option<f64> = None;
    if fs_bytes > 0 {
        let mut s = 0.0f64;
        for i in (0..fs_bytes).rev() {
            s = s * 256.0 + b[at + i] as f64;
        }
        if fcs == 1 {
            s += 256.0;
        }
        at += fs_bytes;
        if s > max {
            return p("it is bigger than a tile should be");
        }
        size = Some(s);
    }
    if single == 1 {
        window = size.unwrap_or(0.0);
    }
    if window > MAX_WINDOW {
        return p("it asks for too much memory");
    }
    // Walk the blocks: each has a 3 byte header saying its kind and size, so the end of the frame is known without decoding.
    let mut regenerated = 0.0f64;
    loop {
        if at + 3 > b.len() {
            return p("it stops short");
        }
        let h = b[at] as usize | (b[at + 1] as usize) << 8 | (b[at + 2] as usize) << 16;
        let last = h & 1;
        let ty = (h >> 1) & 3;
        let n = h >> 3;
        if ty == 3 {
            return p("it has a block of a kind that does not exist");
        }
        if n > MAX_BLOCK {
            return p("it has a block that is too big");
        }
        at += 3;
        if ty == 1 {
            at += 1;
            regenerated += n as f64;
        } else {
            at += n;
            regenerated += if ty == 0 { n as f64 } else { MAX_BLOCK as f64 };
        }
        if at > b.len() {
            return p("it stops short");
        }
        if last == 1 {
            break;
        }
    }
    if checksum == 1 {
        at += 4;
    }
    if at > b.len() {
        return p("it stops short");
    }
    // Raw and repeat blocks add up exactly; compressed ones can give up to a block each: a ceiling, so a runaway is stopped.
    if regenerated > max + MAX_BLOCK as f64 {
        return p("it is bigger than a tile should be");
    }
    if let Some(s) = size {
        if regenerated < s {
            return p("it is smaller than it says");
        }
    }
    Ok((size, at))
}

/// Decompresses one tile of at most `max` bytes. Fails, in a few words, for anything else.
pub fn unzstd(bytes: &[u8], max: f64) -> Result<Vec<u8>, ZstdProblem> {
    let (size, end) = check_frame(bytes, max)?;
    if end != bytes.len() {
        return p("there is more after the end of it");
    }
    let mut dec = ruzstd::decoding::StreamingDecoder::new_with_max_window_size(bytes, MAX_WINDOW as u64).map_err(|_| ZstdProblem("it is damaged"))?;
    let mut out = Vec::new();
    // Read one byte past the most it may give, so a runaway is seen without being held.
    (&mut dec).take(max as u64 + MAX_BLOCK as u64 + 1).read_to_end(&mut out).map_err(|_| ZstdProblem("it is damaged"))?;
    if out.len() as f64 > max + MAX_BLOCK as f64 || size.is_some_and(|s| out.len() as f64 != s) {
        return p("it is not the size it says");
    }
    Ok(out)
}
