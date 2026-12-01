//! Reading a picture file into frames: PNG, animated PNG and GIF with our own readers (so they read the same everywhere), JPEG and WebP
//! with the decoders in the crates (`src/pixel/import/picture.ts`, `gif.ts`, `apng.ts`, `webp.ts`).

use crate::common::{Problem, Res};

#[derive(Clone, Debug)]
pub struct PictureFrame {
    /// RGBA of the whole picture as it looks when this frame shows.
    pub pixels: Vec<u8>,
    /// Milliseconds it shows (missing in a still picture).
    pub delay: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureKind {
    Png,
    Gif,
    Apng,
    Webp,
    Other,
}

#[derive(Clone, Debug)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// One for a still picture, one per frame for a GIF, an animated PNG or an animated WebP.
    pub frames: Vec<PictureFrame>,
    pub kind: PictureKind,
    /// Anything odd the reader noticed.
    pub notes: Vec<String>,
    /// Times it plays: 0 = forever.
    pub loops: Option<u32>,
}

/// The most pixels (width x height x frames) read, so a huge file can't fill the memory.
pub const GIF_MAX_PIXELS: usize = 160_000_000;
pub const GIF_MAX_FRAMES: usize = 10000;

pub fn picture_ext(path: &str) -> bool {
    let l = path.to_lowercase();
    ["png", "apng", "gif", "webp", "jpg", "jpeg", "bmp"].iter().any(|e| l.ends_with(&format!(".{e}")))
}

pub fn is_gif(b: &[u8]) -> bool {
    b.len() > 6 && &b[0..4] == b"GIF8" && (b[4] == b'7' || b[4] == b'9') && b[5] == b'a'
}

pub fn is_png(b: &[u8]) -> bool {
    b.len() > 8 && b[..8] == [137, 80, 78, 71, 13, 10, 26, 10]
}

pub fn is_jpeg(b: &[u8]) -> bool {
    b.len() > 3 && b[0] == 0xff && b[1] == 0xd8 && b[2] == 0xff
}

/// A WebP file whose header says it is animated (the animation flag of the VP8X chunk).
pub fn is_animated_webp(b: &[u8]) -> bool {
    b.len() > 30 && &b[0..4] == b"RIFF" && &b[8..16] == b"WEBPVP8X" && b[20] & 0x02 != 0
}

fn pic_err(s: &str) -> Problem {
    Problem::new(s)
}

// ---------------------------------------------------------------- GIF

/// Browsers show a frame delay of 0 or 1 hundredths as a tenth of a second; so do we.
pub fn gif_delay_ms(centis: u32) -> f64 {
    if centis <= 1 { 100.0 } else { centis as f64 * 10.0 }
}

/// Reads the picture data of one frame: LZW codes of `min_bits` start size, as a list of colour indexes.
fn lzw(data: &[u8], min_bits: u32, count: usize) -> (Vec<u8>, bool) {
    let mut out = vec![0u8; count];
    if !(1..=11).contains(&min_bits) {
        return (out, false);
    }
    let clear = 1usize << min_bits;
    let end = clear + 1;
    let mut prefix = [0i16; 4096];
    let mut suffix = [0u8; 4096];
    for i in 0..clear {
        suffix[i] = i as u8;
        prefix[i] = -1;
    }
    let (mut size, mut next, mut prev): (u32, usize, i64) = (min_bits + 1, end + 1, -1);
    let (mut pos, mut bits, mut acc, mut at) = (0usize, 0u32, 0u32, 0usize);
    let mut stack = [0u8; 4097];
    while pos < count {
        while bits < size && at < data.len() {
            acc |= (data[at] as u32) << bits;
            at += 1;
            bits += 8;
        }
        if bits < size {
            return (out, false);
        }
        let code = (acc & ((1 << size) - 1)) as usize;
        acc >>= size;
        bits -= size;
        if code == clear {
            size = min_bits + 1;
            next = end + 1;
            prev = -1;
            continue;
        }
        if code == end {
            break;
        }
        let mut cur = code;
        let mut sp = 0;
        if prev == -1 {
            if code >= clear {
                return (out, false);
            }
            out[pos] = suffix[code];
            pos += 1;
            prev = code as i64;
            continue;
        }
        if code >= next {
            // The code being built right now: the previous string plus its own first letter.
            if code > next {
                return (out, false);
            }
            stack[sp] = 0;
            sp += 1;
            cur = prev as usize;
        }
        while cur >= clear {
            stack[sp] = suffix[cur];
            sp += 1;
            cur = prefix[cur] as usize;
        }
        let first = suffix[cur];
        stack[sp] = first;
        sp += 1;
        if code >= next {
            stack[0] = first;
        }
        while sp > 0 && pos < count {
            sp -= 1;
            out[pos] = stack[sp];
            pos += 1;
        }
        if next < 4096 {
            prefix[next] = prev as i16;
            suffix[next] = first;
            next += 1;
            if next == 1 << size && size < 12 {
                size += 1;
            }
        }
        prev = code as i64;
    }
    (out, pos >= count)
}

/// Pixel rows of an interlaced frame come in four passes; this is where each stored row belongs.
fn interlace_rows(h: usize) -> Vec<usize> {
    let mut rows = Vec::new();
    for (start, step) in [(0, 8), (4, 8), (2, 4), (1, 2)] {
        let mut y = start;
        while y < h {
            rows.push(y);
            y += step;
        }
    }
    rows
}

pub fn decode_gif(bytes: &[u8]) -> Res<Picture> {
    if !is_gif(bytes) {
        return Err(pic_err("That is not a GIF picture."));
    }
    let mut p = 6usize;
    let byte = |p: usize| bytes.get(p).copied().unwrap_or(0);
    let u16at = |p: usize| byte(p) as usize | (byte(p + 1) as usize) << 8;
    if bytes.len() < 13 {
        return Err(pic_err("That GIF is cut off before its picture starts."));
    }
    let width = u16at(p);
    let height = u16at(p + 2);
    let flags = byte(p + 4);
    p += 7; // size, flags, then the background colour index and aspect ratio: transparent is what browsers show, so we do the same
    if width == 0 || height == 0 {
        return Err(pic_err("That GIF has no size."));
    }
    let mut global: Option<&[u8]> = None;
    if flags & 0x80 != 0 {
        let n = 3 * (1usize << ((flags & 7) + 1));
        global = Some(&bytes[p.min(bytes.len())..(p + n).min(bytes.len())]);
        p += n;
    }
    let mut notes: Vec<String> = Vec::new();
    let mut frames: Vec<PictureFrame> = Vec::new();
    let mut canvas = vec![0u8; width * height * 4];
    let mut loops: Option<u32> = None;
    // What the last frame asked for, done before the next one is drawn.
    let mut dispose = 0u8;
    let mut dispose_rect = (0usize, 0usize, 0usize, 0usize);
    let mut saved: Option<Vec<u8>> = None;
    // The extension just before a picture says its delay, transparent colour and disposal.
    let mut delay = 100.0f64;
    let mut transparent: i32 = -1;
    let mut method = 0u8;

    let sub_blocks = |p: &mut usize| -> Vec<u8> {
        let mut all = Vec::new();
        while *p < bytes.len() {
            let n = bytes[*p] as usize;
            *p += 1;
            if n == 0 {
                break;
            }
            all.extend_from_slice(&bytes[(*p).min(bytes.len())..(*p + n).min(bytes.len())]);
            *p += n;
        }
        all
    };

    let mut cut = false;
    while p < bytes.len() {
        let b = bytes[p];
        p += 1;
        if b == 0x3b {
            break;
        }
        if b == 0x21 {
            let label = byte(p);
            p += 1;
            if label == 0xf9 {
                let data = sub_blocks(&mut p);
                if data.len() >= 4 {
                    method = (data[0] >> 2) & 7;
                    delay = gif_delay_ms(data[1] as u32 | (data[2] as u32) << 8);
                    transparent = if data[0] & 1 != 0 { data[3] as i32 } else { -1 };
                }
            } else if label == 0xff {
                // The loop count: "NETSCAPE2.0" and then a block that starts with 1 and the count.
                let n = byte(p) as usize;
                let head: String = bytes[(p + 1).min(bytes.len())..(p + 1 + n).min(bytes.len())].iter().map(|c| *c as char).collect();
                p += 1 + n;
                let data = sub_blocks(&mut p);
                if (head == "NETSCAPE2.0" || head == "ANIMEXTS1.0") && data.len() >= 3 && data[0] == 1 {
                    loops = Some(data[1] as u32 | (data[2] as u32) << 8);
                }
            } else {
                sub_blocks(&mut p);
            }
            continue;
        }
        if b != 0x2c {
            // Not a block we know: the file is damaged from here on.
            cut = true;
            break;
        }
        if p + 9 > bytes.len() {
            cut = true;
            break;
        }
        let left = u16at(p);
        let top = u16at(p + 2);
        let w = u16at(p + 4);
        let h = u16at(p + 6);
        let fl = byte(p + 8);
        p += 9;
        let mut table = global;
        if fl & 0x80 != 0 {
            let n = 3 * (1usize << ((fl & 7) + 1));
            table = Some(&bytes[p.min(bytes.len())..(p + n).min(bytes.len())]);
            p += n;
        }
        let min_bits = byte(p) as u32;
        p += 1;
        let data = sub_blocks(&mut p);
        let Some(table) = table else { return Err(pic_err("That GIF has no colours.")) };
        if frames.len() >= GIF_MAX_FRAMES || (frames.len() + 1) * width * height > GIF_MAX_PIXELS {
            notes.push(format!("Only the first {} frames were read; the file is bigger than Frameling reads in one go.", frames.len()));
            break;
        }
        let (out, complete) = lzw(&data, min_bits, w * h);
        if !complete && !out.iter().any(|v| *v != 0) {
            cut = true;
            break;
        }
        if !complete {
            cut = true;
        }
        // First, what the frame before asked for.
        if !frames.is_empty() {
            if dispose == 2 {
                for y in dispose_rect.1..(dispose_rect.1 + dispose_rect.3).min(height) {
                    for x in dispose_rect.0.min(width)..(dispose_rect.0 + dispose_rect.2).min(width) {
                        let o = (y * width + x) * 4;
                        canvas[o..o + 4].fill(0);
                    }
                }
            } else if dispose == 3 {
                if let Some(s) = &saved {
                    canvas.copy_from_slice(s);
                }
            }
        }
        saved = (method == 3).then(|| canvas.clone());
        let rows = (fl & 0x40 != 0).then(|| interlace_rows(h));
        for row in 0..h {
            let y = top + rows.as_ref().map(|r| r[row]).unwrap_or(row);
            if y >= height {
                continue;
            }
            for col in 0..w {
                let x = left + col;
                if x >= width {
                    continue;
                }
                let idx = out[row * w + col];
                if idx as i32 == transparent {
                    continue;
                }
                let o = (y * width + x) * 4;
                let c = idx as usize * 3;
                if c + 2 >= table.len() {
                    continue;
                }
                canvas[o..o + 3].copy_from_slice(&table[c..c + 3]);
                canvas[o + 3] = 255;
            }
        }
        if left + w > width || top + h > height {
            notes.push("A frame reaches outside the picture; the part outside was cut off.".into());
        }
        frames.push(PictureFrame { pixels: canvas.clone(), delay: Some(delay) });
        dispose = method;
        dispose_rect = (left, top, w, h);
        // The extension only applies to the picture right after it.
        delay = 100.0;
        transparent = -1;
        method = 0;
        if cut {
            break;
        }
    }
    if frames.is_empty() {
        return Err(pic_err("That GIF has no pictures in it."));
    }
    if cut {
        notes.push("The file ends early, so the last part of the animation is missing.".into());
    }
    let mut seen = Vec::new();
    notes.retain(|n| if seen.contains(n) { false } else { seen.push(n.clone()); true });
    Ok(Picture { width, height, frames, kind: PictureKind::Gif, notes, loops })
}

// ---------------------------------------------------------------- PNG and APNG

/// A still PNG as RGBA, 8 bits a channel (the png crate reads every kind, interlaced ones too).
pub fn decode_png(bytes: &[u8]) -> Res<(usize, usize, Vec<u8>)> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().map_err(|e| Problem(format!("{e}")))?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or_else(|| pic_err("The PNG picture is too big."))?];
    let info = reader.next_frame(&mut buf).map_err(|e| Problem(format!("{e}")))?;
    let (w, h) = (info.width as usize, info.height as usize);
    let data = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => data.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return Err(pic_err("The PNG picture could not be expanded.")),
    };
    Ok((w, h, rgba))
}

fn be32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

pub fn is_apng(b: &[u8]) -> bool {
    if b.len() < 40 || !is_png(b) {
        return false;
    }
    let mut at = 8;
    while at + 12 <= b.len() {
        let len = be32(b, at) as usize;
        match &b[at + 4..at + 8] {
            b"acTL" => return true,
            b"IDAT" | b"IEND" => return false,
            _ => {}
        }
        at += 12 + len;
    }
    false
}

/// Same rule as GIF: a delay of 0 or a hundredth of a second shows as a tenth, as browsers do.
pub fn apng_delay_ms(num: u32, den: u32) -> f64 {
    let ms = crate::common::round(num as f64 * 1000.0 / if den == 0 { 100.0 } else { den as f64 });
    if ms <= 10.0 { 100.0 } else { ms }
}

fn png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut c = flate2::Crc::new();
    c.update(&out[start..]);
    out.extend_from_slice(&c.sum().to_be_bytes());
}

/// Reads every frame of an APNG. Gives a Problem in plain words when it can't.
pub fn decode_apng(bytes: &[u8]) -> Res<Picture> {
    let prob = |s: &str| Problem::new(s);
    if bytes.len() < 20 || !is_png(bytes) {
        return Err(prob("Not a PNG picture."));
    }
    // The chunks, checked as the PNG reader checks them.
    let mut chunks: Vec<([u8; 4], &[u8])> = Vec::new();
    let mut at = 8;
    while at + 12 <= bytes.len() {
        let len = be32(bytes, at) as usize;
        let kind: [u8; 4] = bytes[at + 4..at + 8].try_into().unwrap();
        if at + 12 + len > bytes.len() {
            return Err(prob("The PNG picture is cut short."));
        }
        let mut c = flate2::Crc::new();
        c.update(&bytes[at + 4..at + 8 + len]);
        if c.sum() != be32(bytes, at + 8 + len) {
            return Err(prob("The PNG picture is damaged."));
        }
        chunks.push((kind, &bytes[at + 8..at + 8 + len]));
        at += 12 + len;
        if &kind == b"IEND" {
            break;
        }
    }
    let find = |k: &[u8; 4]| chunks.iter().find(|c| &c.0 == k).map(|c| c.1);
    let head = find(b"IHDR").filter(|h| h.len() >= 13).ok_or_else(|| prob("The PNG picture has no header."))?;
    let (w_all, h_all) = (be32(head, 0) as usize, be32(head, 4) as usize);
    if w_all < 1 || h_all < 1 || w_all * h_all > 1 << 28 {
        return Err(prob("The animated PNG has an odd size."));
    }
    let actl = find(b"acTL").filter(|a| a.len() >= 8).ok_or_else(|| prob("That PNG is not animated."))?;
    let loops = be32(actl, 4);
    let (plte, trns) = (find(b"PLTE"), find(b"tRNS"));
    let mut notes: Vec<String> = Vec::new();

    struct Ctl {
        width: usize,
        height: usize,
        x: usize,
        y: usize,
        delay: f64,
        dispose: u8,
        blend: u8,
    }
    // Frames in file order: each starts at an fcTL chunk and takes the IDAT (first frame) or fdAT pieces that follow it. Picture data
    // with no fcTL before it is a stand-in for viewers that can't animate, and is left out.
    let mut found: Vec<(Ctl, Vec<u8>)> = Vec::new();
    for (kind, d) in &chunks {
        if kind == b"fcTL" && d.len() >= 26 {
            let (w, h, x, y) = (be32(d, 4) as usize, be32(d, 8) as usize, be32(d, 12) as usize, be32(d, 16) as usize);
            if w < 1 || h < 1 || x + w > w_all || y + h > h_all {
                return Err(prob("A frame of the animated PNG lies outside the picture, so the file may be damaged."));
            }
            let delay = apng_delay_ms((d[20] as u32) << 8 | d[21] as u32, (d[22] as u32) << 8 | d[23] as u32);
            found.push((Ctl { width: w, height: h, x, y, delay, dispose: d[24], blend: d[25] }, Vec::new()));
        } else if kind == b"IDAT" && found.len() == 1 {
            found[0].1.extend_from_slice(d);
        } else if kind == b"fdAT" && !found.is_empty() && d.len() > 4 {
            found.last_mut().unwrap().1.extend_from_slice(&d[4..]);
        }
    }
    if found.is_empty() || found.iter().any(|f| f.1.is_empty()) {
        return Err(prob("The animated PNG has a frame with no picture in it, so the file may be damaged."));
    }
    let mut frames: Vec<PictureFrame> = Vec::new();
    let mut canvas = vec![0u8; w_all * h_all * 4];
    for (i, (ctl, data)) in found.iter().enumerate() {
        if frames.len() >= GIF_MAX_FRAMES || (frames.len() + 1) * w_all * h_all > GIF_MAX_PIXELS {
            notes.push(format!("The animation has {} frames; only the first {} were read, to keep memory in check.", found.len(), frames.len()));
            break;
        }
        // The frame as a PNG of its own.
        let mut one = vec![137, 80, 78, 71, 13, 10, 26, 10];
        let mut ih = head[..13].to_vec();
        ih[0..4].copy_from_slice(&(ctl.width as u32).to_be_bytes());
        ih[4..8].copy_from_slice(&(ctl.height as u32).to_be_bytes());
        png_chunk(&mut one, b"IHDR", &ih);
        if let Some(p) = plte {
            png_chunk(&mut one, b"PLTE", p);
        }
        if let Some(t) = trns {
            png_chunk(&mut one, b"tRNS", t);
        }
        png_chunk(&mut one, b"IDAT", data);
        png_chunk(&mut one, b"IEND", &[]);
        let (_, _, px) = decode_png(&one).map_err(|e| Problem(format!("{}.", e.0.trim_end_matches('.'))))?;
        // What the canvas held under the frame, for a frame that says "go back to what was there".
        let dispose = if i == 0 && ctl.dispose == 2 { 1 } else { ctl.dispose };
        let under = (dispose == 2).then(|| canvas.clone());
        for y in 0..ctl.height {
            for x in 0..ctl.width {
                let s = (y * ctl.width + x) * 4;
                let o = ((y + ctl.y) * w_all + x + ctl.x) * 4;
                let sa = px[s + 3];
                if ctl.blend == 0 || sa == 255 {
                    canvas[o..o + 4].copy_from_slice(&px[s..s + 4]);
                } else if sa > 0 {
                    // Source over, with colours that are not premultiplied.
                    let da = canvas[o + 3] as f64;
                    let sa = sa as f64;
                    let oa = sa + da * (255.0 - sa) / 255.0;
                    for k in 0..3 {
                        canvas[o + k] = crate::aseprite::convert::clamped_byte((px[s + k] as f64 * sa + canvas[o + k] as f64 * da * (255.0 - sa) / 255.0) / oa);
                    }
                    canvas[o + 3] = crate::aseprite::convert::clamped_byte(oa);
                }
            }
        }
        frames.push(PictureFrame { pixels: canvas.clone(), delay: Some(ctl.delay) });
        if dispose == 1 {
            for y in 0..ctl.height {
                let a = ((y + ctl.y) * w_all + ctl.x) * 4;
                canvas[a..a + ctl.width * 4].fill(0);
            }
        } else if let Some(u) = under {
            canvas = u;
        }
    }
    Ok(Picture { width: w_all, height: h_all, frames, kind: PictureKind::Apng, notes, loops: Some(loops) })
}

// ---------------------------------------------------------------- WebP and JPEG

fn u24(b: &[u8], at: usize) -> usize {
    b[at] as usize | (b[at + 1] as usize) << 8 | (b[at + 2] as usize) << 16
}

fn u32le(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize
}

fn webp_chunk(kind: &[u8], data: &[u8]) -> Vec<u8> {
    let mut out = kind.to_vec();
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    if data.len() & 1 == 1 {
        out.push(0);
    }
    out
}

/// A still WebP file holding the given picture chunks (`ALPH` + `VP8 `, or `VP8L`), `w` x `h` big.
fn webp_still(w: usize, h: usize, parts: &[Vec<u8>], alpha: bool) -> Vec<u8> {
    let mut head = [0u8; 10];
    head[0] = if alpha { 0x10 } else { 0 };
    head[4..7].copy_from_slice(&((w - 1) as u32).to_le_bytes()[..3]);
    head[7..10].copy_from_slice(&((h - 1) as u32).to_le_bytes()[..3]);
    let mut body = webp_chunk(b"VP8X", &head);
    for p in parts {
        body.extend_from_slice(p);
    }
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&((4 + body.len()) as u32).to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend_from_slice(&body);
    out
}

struct WebpFrame {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    delay: usize,
    blend: bool,
    dispose_to_background: bool,
    file: Vec<u8>,
}

/// The frames of an animated WebP, taken apart: each is decoded as a still WebP and laid over the others the way the file says.
fn decode_animated_webp(b: &[u8]) -> Res<Picture> {
    if b.len() < 30 || &b[0..4] != b"RIFF" || &b[8..12] != b"WEBP" {
        return Err(pic_err("That is not a WebP picture."));
    }
    let end = b.len().min(8 + u32le(b, 4));
    let (mut width, mut height, mut animated, mut loops) = (0, 0, false, 0u32);
    let mut frames: Vec<WebpFrame> = Vec::new();
    let mut at = 12;
    while at + 8 <= end {
        let kind = &b[at..at + 4];
        let len = u32le(b, at + 4);
        if at + 8 + len > b.len() {
            return Err(pic_err("The WebP picture is cut short."));
        }
        let data = &b[at + 8..at + 8 + len];
        if kind == b"VP8X" && len >= 10 {
            animated = data[0] & 0x02 != 0;
            width = u24(data, 4) + 1;
            height = u24(data, 7) + 1;
        } else if kind == b"ANIM" && len >= 6 {
            loops = data[4] as u32 | (data[5] as u32) << 8;
        } else if kind == b"ANMF" && len > 16 {
            let (w, h) = (u24(data, 6) + 1, u24(data, 9) + 1);
            // The frame's own picture chunks follow its 16 byte header.
            let mut parts: Vec<Vec<u8>> = Vec::new();
            let (mut alpha, mut has_picture, mut lossless) = (false, false, false);
            let mut k = 16;
            while k + 8 <= data.len() {
                let t = &data[k..k + 4];
                let n = u32le(data, k + 4);
                if k + 8 + n > data.len() {
                    return Err(pic_err("A frame of the WebP picture is cut short."));
                }
                if t == b"ALPH" {
                    alpha = true;
                }
                if t == b"VP8 " || t == b"VP8L" {
                    has_picture = true;
                }
                if t == b"VP8L" {
                    lossless = true;
                }
                if t == b"ALPH" || t == b"VP8 " || t == b"VP8L" {
                    parts.push(webp_chunk(t, &data[k + 8..k + 8 + n]));
                }
                k += 8 + n + (n & 1);
            }
            if !has_picture {
                return Err(pic_err("A frame of the WebP picture has no picture in it."));
            }
            // A lossless frame can carry see-through pixels without an ALPH chunk, so the flag follows the file's own.
            frames.push(WebpFrame { x: u24(data, 0) * 2, y: u24(data, 3) * 2, width: w, height: h, delay: u24(data, 12), blend: data[15] & 2 == 0, dispose_to_background: data[15] & 1 != 0, file: webp_still(w, h, &parts, alpha || lossless) });
        }
        at += 8 + len + (len & 1);
    }
    if !animated || frames.is_empty() {
        return Err(pic_err("That WebP picture is not animated."));
    }
    if width < 1 || height < 1 {
        return Err(pic_err("The WebP picture has an odd size."));
    }
    if frames.iter().any(|f| f.x + f.width > width || f.y + f.height > height) {
        return Err(pic_err("A frame of the WebP picture lies outside the picture, so the file may be damaged."));
    }
    let total = frames.len();
    let mut out: Vec<PictureFrame> = Vec::new();
    let mut notes = Vec::new();
    let mut canvas = vec![0u8; width * height * 4];
    for f in &frames {
        if out.len() >= GIF_MAX_FRAMES || (out.len() + 1) * width * height > GIF_MAX_PIXELS {
            notes.push(format!("The animation has {total} frames; only the first {} were read, to keep memory in check.", out.len()));
            break;
        }
        let (_, _, px) = webp_still_rgba(&f.file)?;
        for y in 0..f.height {
            for x in 0..f.width {
                let s = (y * f.width + x) * 4;
                let o = ((y + f.y) * width + x + f.x) * 4;
                let sa = px[s + 3];
                if !f.blend || sa == 255 {
                    canvas[o..o + 4].copy_from_slice(&px[s..s + 4]);
                } else if sa > 0 {
                    // Source over, with colours that are not premultiplied.
                    let (da, saf) = (canvas[o + 3] as f64, sa as f64);
                    let oa = saf + da * (255.0 - saf) / 255.0;
                    for k in 0..3 {
                        canvas[o + k] = crate::aseprite::convert::clamped_byte((px[s + k] as f64 * saf + canvas[o + k] as f64 * da * (255.0 - saf) / 255.0) / oa);
                    }
                    canvas[o + 3] = crate::aseprite::convert::clamped_byte(oa);
                }
            }
        }
        out.push(PictureFrame { pixels: canvas.clone(), delay: Some(if f.delay <= 10 { 100.0 } else { f.delay as f64 }) });
        if f.dispose_to_background {
            for y in 0..f.height {
                let a = ((y + f.y) * width + f.x) * 4;
                canvas[a..a + f.width * 4].fill(0);
            }
        }
    }
    Ok(Picture { width, height, frames: out, kind: PictureKind::Webp, notes, loops: Some(loops) })
}

/// A still WebP as RGBA.
fn webp_still_rgba(bytes: &[u8]) -> Res<(usize, usize, Vec<u8>)> {
    let bad = || pic_err("Frameling could not read that picture. It may be damaged, or not a picture.");
    let mut dec = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).map_err(|_| bad())?;
    let (w, h) = dec.dimensions();
    let has_alpha = dec.has_alpha();
    let mut buf = vec![0u8; dec.output_buffer_size().ok_or_else(bad)?];
    dec.read_image(&mut buf).map_err(|_| bad())?;
    let px: Vec<u8> = if has_alpha { buf } else { buf.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect() };
    Ok((w as usize, h as usize, px))
}

fn decode_webp(bytes: &[u8]) -> Res<Picture> {
    let (width, height, px) = webp_still_rgba(bytes)?;
    Ok(Picture { width, height, frames: vec![PictureFrame { pixels: px, delay: None }], kind: PictureKind::Webp, notes: Vec::new(), loops: None })
}

fn decode_jpeg(bytes: &[u8]) -> Res<Picture> {
    use zune_jpeg::zune_core::{colorspace::ColorSpace, options::DecoderOptions};
    let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut dec = zune_jpeg::JpegDecoder::new_with_options(zune_jpeg::zune_core::bytestream::ZCursor::new(bytes), opts);
    let px = dec.decode().map_err(|_| pic_err("Frameling could not read that picture. It may be damaged, or not a picture."))?;
    let info = dec.info().ok_or_else(|| pic_err("Frameling could not read that picture."))?;
    Ok(Picture { width: info.width as usize, height: info.height as usize, frames: vec![PictureFrame { pixels: px, delay: None }], kind: PictureKind::Other, notes: Vec::new(), loops: None })
}

/// A picture from the bytes of a file. Gives a Problem in plain words when it can't.
pub fn decode_picture(bytes: &[u8]) -> Res<Picture> {
    if is_gif(bytes) {
        return decode_gif(bytes);
    }
    let mut notes: Vec<String> = Vec::new();
    if is_png(bytes) && is_apng(bytes) {
        match decode_apng(bytes) {
            Ok(a) => return Ok(a),
            // The page can still show its first picture.
            Err(e) => notes.push(format!("{}, so only its first picture was taken.", e.0.trim_end_matches('.'))),
        }
    }
    if is_animated_webp(bytes) {
        match decode_animated_webp(bytes) {
            Ok(p) if p.frames.len() > 1 => return Ok(p),
            _ => notes.push("This is an animated WebP, but this computer could not read its frames, so only the first picture was taken.".into()),
        }
    }
    if is_png(bytes) {
        if let Ok((w, h, px)) = decode_png(bytes) {
            return Ok(Picture { width: w, height: h, frames: vec![PictureFrame { pixels: px, delay: None }], kind: PictureKind::Png, notes, loops: None });
        }
    }
    let mut p = if crate::bmp::is_bmp(bytes) {
        let (width, height, px) = crate::bmp::decode_bmp(bytes)?;
        Picture { width, height, frames: vec![PictureFrame { pixels: px, delay: None }], kind: PictureKind::Other, notes: Vec::new(), loops: None }
    } else if is_jpeg(bytes) {
        decode_jpeg(bytes)?
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        decode_webp(bytes)?
    } else {
        return Err(pic_err("Frameling could not read that picture. It may be damaged, or not a picture."));
    };
    p.notes.extend(notes);
    Ok(p)
}
