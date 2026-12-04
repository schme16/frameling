//! JPEG and WebP pictures (`src/export/webp.ts`, `encode.ts`, `formats/jpeg.ts`, `formats/webp.ts`). Today's gets its still pictures
//! from the browser's own encoders and packs them into a moving WebP itself; here the stills come from libjpeg-style and libwebp
//! encoders, and the packing is the same plain RIFF writing as today's, so the same stills give the same file.

use crate::settings::ExportSettings;
use anyhow::{anyhow, Result};
use fl_render::golden::Image;

pub const DEFAULT_JPEG_QUALITY: u32 = 90;
pub const DEFAULT_WEBP_QUALITY: u32 = 85;

fn clamp_quality(q: Option<f64>, fallback: u32) -> u32 {
    match q {
        Some(q) if q.is_finite() => (q.round().clamp(1.0, 100.0)) as u32,
        _ => fallback,
    }
}

/// JPEG quality as 1 to 100 (missing or odd values give 90).
pub fn jpeg_quality_of(s: &ExportSettings) -> u32 {
    clamp_quality(s.jpeg_quality, DEFAULT_JPEG_QUALITY)
}

/// WebP quality as 1 to 100 (missing or odd values give 85).
pub fn webp_quality_of(s: &ExportSettings) -> u32 {
    clamp_quality(s.webp_quality, DEFAULT_WEBP_QUALITY)
}

/// Lossless WebP when asked, and by default for pixel art, where a lossy picture smears the hard edges.
pub fn webp_lossless_of(s: &ExportSettings, pixel_art: bool) -> bool {
    s.webp_lossless.unwrap_or(pixel_art)
}

/// The picture painted over white, for a format that has no see-through (JPEG would turn it black).
pub fn on_white(img: &Image) -> Image {
    let mut out = img.rgba.clone();
    for p in out.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a == 255 {
            continue;
        }
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
        }
        p[3] = 255;
    }
    Image { width: img.width, height: img.height, rgba: out }
}

/// A JPEG of the picture (flattened onto white first). Quality 90 and over keeps the colour at full detail, as a canvas's does.
pub fn encode_jpeg(img: &Image, quality: u32) -> Result<Vec<u8>> {
    use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
    if img.width > 65535 || img.height > 65535 {
        return Err(anyhow!("That picture is too big for a JPEG."));
    }
    let flat = on_white(img);
    let rgb: Vec<u8> = flat.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut out = Vec::new();
    let mut enc = Encoder::new(&mut out, quality.clamp(1, 100) as u8);
    enc.set_sampling_factor(if quality >= 90 { SamplingFactor::R_4_4_4 } else { SamplingFactor::R_4_2_0 });
    enc.encode(&rgb, img.width as u16, img.height as u16, ColorType::Rgb).map_err(|e| anyhow!("JPEG: {e}"))?;
    Ok(out)
}

/// A still WebP of the picture: lossless, or lossy at `quality` (1 to 100).
pub fn encode_webp_still(img: &Image, quality: u32, lossless: bool) -> Result<Vec<u8>> {
    let enc = webp::Encoder::from_rgba(&img.rgba, img.width, img.height);
    let mem = if lossless { enc.encode_lossless() } else { enc.encode(quality.clamp(1, 100) as f32) };
    Ok(mem.to_vec())
}

/// A still WebP file read back into plain RGBA (the timelapse's kept pictures). None when it isn't one.
pub fn decode_webp(bytes: &[u8]) -> Option<Image> {
    let d = webp::Decoder::new(bytes).decode()?;
    let (width, height) = (d.width(), d.height());
    let px: &[u8] = &d;
    let rgba = if d.is_alpha() { px.to_vec() } else { px.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect() };
    Some(Image { width, height, rgba })
}

// ---------------------------------------------------------------- moving WebP

fn fourcc(b: &[u8], at: usize) -> &[u8] {
    &b[at..at + 4]
}

fn u32le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn put24(b: &mut [u8], at: usize, v: u32) {
    b[at] = (v & 255) as u8;
    b[at + 1] = ((v >> 8) & 255) as u8;
    b[at + 2] = ((v >> 16) & 255) as u8;
}

/// One chunk: four letters, the length, the data, and a spare byte when the length is odd.
pub fn webp_chunk(kind: &str, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(9 + data.len());
    out.extend_from_slice(kind.as_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    if data.len() & 1 == 1 {
        out.push(0);
    }
    out
}

fn riff(chunks: &[Vec<u8>]) -> Vec<u8> {
    let size: usize = 4 + chunks.iter().map(Vec::len).sum::<usize>();
    let mut out = Vec::with_capacity(8 + size);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(b"WEBP");
    for c in chunks {
        out.extend_from_slice(c);
    }
    out
}

/// The picture lifted out of a still WebP file.
pub struct StillPicture {
    /// The chunks that make the picture: `ALPH` (when it has see-through parts) and `VP8 `, or `VP8L`.
    pub chunks: Vec<Vec<u8>>,
    /// True when the picture can be see-through.
    pub alpha: bool,
    pub lossless: bool,
}

pub fn still_picture(file: &[u8]) -> Result<StillPicture> {
    if file.len() < 20 || fourcc(file, 0) != b"RIFF" || fourcc(file, 8) != b"WEBP" {
        return Err(anyhow!("The encoder gave back something that is not a WebP picture."));
    }
    let end = file.len().min(8 + u32le(file, 4) as usize);
    let (mut chunks, mut alpha, mut lossless, mut image) = (Vec::new(), false, false, false);
    let mut at = 12;
    while at + 8 <= end {
        let kind = fourcc(file, at);
        let len = u32le(file, at + 4) as usize;
        if at + 8 + len > file.len() {
            return Err(anyhow!("The WebP picture came back cut short."));
        }
        let data = &file[at + 8..at + 8 + len];
        match kind {
            b"VP8X" => alpha = alpha || (data[0] & 0x10) != 0,
            b"ALPH" => {
                alpha = true;
                chunks.push(webp_chunk("ALPH", data));
            }
            b"VP8 " => {
                image = true;
                chunks.push(webp_chunk("VP8 ", data));
            }
            b"VP8L" => {
                image = true;
                lossless = true;
                // The lossless header (after its signature byte) ends with a see-through flag: bit 4 of its fourth byte.
                alpha = alpha || (data.len() > 4 && (data[4] & 0x10) != 0);
                chunks.push(webp_chunk("VP8L", data));
            }
            _ => {}
        }
        at += 8 + len + (len & 1);
    }
    if !image {
        return Err(anyhow!("The WebP picture has no picture in it."));
    }
    Ok(StillPicture { chunks, alpha, lossless })
}

pub struct WebpFrameIn {
    pub file: Vec<u8>,
    /// How long it shows, in thousandths of a second.
    pub ms: u32,
}

pub struct WebpOut {
    pub width: u32,
    pub height: u32,
    pub r#loop: bool,
}

/// The longest one frame can show: 24 bits of milliseconds.
pub const WEBP_MAX_MS: u32 = 0xff_ffff;

/// Packs the frames into one moving WebP. Every frame is the whole picture and replaces the one before it.
pub fn build_animated_webp(frames: &[WebpFrameIn], out: &WebpOut) -> Result<Vec<u8>> {
    if frames.is_empty() {
        return Err(anyhow!("There are no frames to pack."));
    }
    if out.width < 1 || out.height < 1 || out.width > 16_777_216 || out.height > 16_777_216 {
        return Err(anyhow!("That picture size cannot go in a WebP."));
    }
    let mut alpha = false;
    let mut parts: Vec<Vec<u8>> = Vec::new();
    for f in frames {
        let pic = still_picture(&f.file)?;
        alpha = alpha || pic.alpha;
        let mut body = vec![0u8; 16];
        put24(&mut body, 6, out.width - 1);
        put24(&mut body, 9, out.height - 1);
        put24(&mut body, 12, f.ms.clamp(1, WEBP_MAX_MS));
        // Bit 1: do not blend with what is there, so a frame with see-through parts replaces it.
        body[15] = 0x02;
        for c in &pic.chunks {
            body.extend_from_slice(c);
        }
        parts.push(webp_chunk("ANMF", &body));
    }
    let mut vp8x = vec![0u8; 10];
    vp8x[0] = 0x02 | if alpha { 0x10 } else { 0 };
    put24(&mut vp8x, 4, out.width - 1);
    put24(&mut vp8x, 7, out.height - 1);
    let mut anim = vec![0u8; 6];
    anim[4] = if out.r#loop { 0 } else { 1 };
    let mut all = vec![webp_chunk("VP8X", &vp8x), webp_chunk("ANIM", &anim)];
    all.extend(parts);
    Ok(riff(&all))
}

/// Milliseconds each frame shows at `fps`, rounded across the run so the total stays true (24 fps gives 41, 42, 41...).
pub fn webp_delays(count: usize, fps: f64) -> Vec<u32> {
    let mut out = Vec::with_capacity(count);
    let mut prev = 0i64;
    for i in 0..count {
        let t = js_round(((i + 1) as f64 * 1000.0) / fps.max(0.001));
        out.push((t - prev).max(1) as u32);
        prev = (prev + 1).max(t);
    }
    out
}

/// `Math.round`: halves go up.
fn js_round(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Image {
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(&f(x, y));
            }
        }
        Image::new(w, h, rgba).unwrap()
    }

    #[test]
    fn delays_keep_the_total_true() {
        assert_eq!(webp_delays(6, 24.0), [42, 41, 42, 42, 41, 42]);
        assert_eq!(webp_delays(3, 1000.0), [1, 1, 1]);
        assert_eq!(webp_delays(24, 24.0).iter().sum::<u32>(), 1000);
    }

    #[test]
    fn quality_has_defaults_and_limits() {
        let mut s = ExportSettings::default();
        assert_eq!((jpeg_quality_of(&s), webp_quality_of(&s)), (90, 85));
        s.jpeg_quality = Some(500.0);
        s.webp_quality = Some(f64::NAN);
        assert_eq!((jpeg_quality_of(&s), webp_quality_of(&s)), (100, 85));
        s.jpeg_quality = Some(0.2);
        assert_eq!(jpeg_quality_of(&s), 1);
        assert!(webp_lossless_of(&s, true));
        s.webp_lossless = Some(false);
        assert!(!webp_lossless_of(&s, true));
    }

    #[test]
    fn see_through_goes_white() {
        let img = picture(2, 1, |x, _| if x == 0 { [0, 0, 0, 0] } else { [0, 0, 0, 128] });
        let flat = on_white(&img);
        assert_eq!(&flat.rgba[..4], &[255, 255, 255, 255]);
        assert_eq!(flat.rgba[7], 255);
        assert!((flat.rgba[4] as i32 - 127).abs() <= 1);
    }

    #[test]
    fn a_jpeg_comes_back_close() {
        let img = picture(48, 32, |x, y| [(x * 5) as u8, (y * 7) as u8, 128, 255]);
        let bytes = encode_jpeg(&img, 90).unwrap();
        assert_eq!(&bytes[..2], &[0xff, 0xd8]);
        let mut dec = zune_jpeg::JpegDecoder::new(zune_jpeg::zune_core::bytestream::ZCursor::new(&bytes));
        let px = dec.decode().unwrap();
        let info = dec.info().unwrap();
        assert_eq!((info.width as u32, info.height as u32), (48, 32));
        let worst = px.iter().zip(img.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]])).map(|(a, b)| (*a as i32 - b as i32).abs()).max().unwrap();
        assert!(worst <= 12, "{worst}");
    }

    #[test]
    fn lossless_webp_is_exact_and_lossy_is_close() {
        let img = picture(33, 17, |x, y| [(x * 7) as u8, (y * 11) as u8, 200, if x < 8 { 0 } else { 255 }]);
        let exact = encode_webp_still(&img, 85, true).unwrap();
        let back = webp::Decoder::new(&exact).decode().unwrap();
        assert_eq!((back.width(), back.height()), (33, 17));
        // Pixels under full see-through may lose their colour, so compare only what shows.
        for (a, b) in back.chunks_exact(4).zip(img.rgba.chunks_exact(4)) {
            assert_eq!(a[3], b[3]);
            if b[3] != 0 {
                assert_eq!(a, b);
            }
        }
        let lossy = encode_webp_still(&img, 85, false).unwrap();
        assert!(still_picture(&lossy).unwrap().alpha);
        assert!(!still_picture(&lossy).unwrap().lossless);
        assert!(still_picture(&exact).unwrap().lossless);
    }

    #[test]
    fn frames_pack_into_a_moving_webp() {
        let a = picture(16, 16, |x, _| [x as u8 * 10, 0, 0, 255]);
        let b = picture(16, 16, |_, y| [0, y as u8 * 10, 0, 90]);
        let frames = [WebpFrameIn { file: encode_webp_still(&a, 85, true).unwrap(), ms: 83 }, WebpFrameIn { file: encode_webp_still(&b, 85, true).unwrap(), ms: 250 }];
        let bytes = build_animated_webp(&frames, &WebpOut { width: 16, height: 16, r#loop: true }).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(u32le(&bytes, 4) as usize + 8, bytes.len());
        assert_eq!(&bytes[12..16], b"VP8X");
        assert_eq!(bytes[20] & 0x12, 0x12, "animation and see-through flags");
        let dec = webp::AnimDecoder::new(&bytes).decode().unwrap();
        assert!(dec.has_animation());
        let stamps: Vec<i32> = dec.into_iter().map(|f| f.get_time_ms()).collect();
        assert_eq!(stamps, [83, 333]);
        assert!(build_animated_webp(&[], &WebpOut { width: 1, height: 1, r#loop: true }).is_err());
    }
}
