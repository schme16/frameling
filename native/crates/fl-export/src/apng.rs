//! Animated PNG (`src/export/apng.ts`): every frame is a full RGBA picture, so soft edges and see-through backgrounds survive
//! (a GIF cannot do that).

use anyhow::{anyhow, Result};
use fl_render::golden::Image;

/// Delays as thousandths of a second, rounded cumulatively so the total stays true at fps like 24 or 12.
pub fn apng_delays(count: usize, fps: f64) -> Vec<u16> {
    let mut out = Vec::with_capacity(count);
    let mut prev = 0.0f64;
    for i in 0..count {
        let t = (((i + 1) as f64 * 1000.0) / fps + 0.5).floor();
        out.push((t - prev).max(1.0) as u16);
        prev = (prev + 1.0).max(t);
    }
    out
}

/// The frames as one animated PNG. `loop_forever` false plays once.
pub fn encode_apng(frames: &[&Image], fps: f64, loop_forever: bool) -> Result<Vec<u8>> {
    let first = frames.first().ok_or_else(|| anyhow!("an animated PNG needs a frame"))?;
    let (w, h) = (first.width, first.height);
    if frames.iter().any(|f| f.width != w || f.height != h) {
        return Err(anyhow!("Every frame must be the same size"));
    }
    let delays = apng_delays(frames.len(), fps);
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    enc.set_animated(frames.len() as u32, if loop_forever { 0 } else { 1 }).map_err(|e| anyhow!("APNG: {e}"))?;
    // Replace what is there, so see-through pixels stay see-through, and leave each frame as it is.
    enc.set_blend_op(png::BlendOp::Source).map_err(|e| anyhow!("APNG: {e}"))?;
    enc.set_dispose_op(png::DisposeOp::None).map_err(|e| anyhow!("APNG: {e}"))?;
    let mut writer = enc.write_header().map_err(|e| anyhow!("APNG: {e}"))?;
    for (i, f) in frames.iter().enumerate() {
        writer.set_frame_delay(delays[i.min(delays.len() - 1)], 1000).map_err(|e| anyhow!("APNG: {e}"))?;
        writer.write_image_data(&f.rgba).map_err(|e| anyhow!("APNG: {e}"))?;
    }
    writer.finish().map_err(|e| anyhow!("APNG: {e}"))?;
    Ok(out)
}

/// What an animated PNG says about itself, read back (the number of plays and each frame's delay in thousandths of a second).
pub fn read_apng(bytes: &[u8]) -> Result<(u32, Vec<(u16, u16)>, Vec<Image>)> {
    let dec = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut r = dec.read_info().map_err(|e| anyhow!("APNG: {e}"))?;
    let (n, plays) = r.info().animation_control.map(|a| (a.num_frames, a.num_plays)).ok_or_else(|| anyhow!("not an animated PNG"))?;
    let mut delays = Vec::new();
    let mut frames = Vec::new();
    for _ in 0..n {
        let mut buf = vec![0u8; r.output_buffer_size().ok_or_else(|| anyhow!("too big"))?];
        let info = r.next_frame(&mut buf).map_err(|e| anyhow!("APNG: {e}"))?;
        let fc = r.info().frame_control.ok_or_else(|| anyhow!("a frame has no control chunk"))?;
        delays.push((fc.delay_num, fc.delay_den));
        buf.truncate(info.buffer_size());
        frames.push(Image::new(info.width, info.height, buf)?);
    }
    Ok((plays, delays, frames))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_keep_the_total_true() {
        assert_eq!(apng_delays(3, 12.0), vec![83, 84, 83]);
        assert_eq!(apng_delays(24, 24.0).iter().map(|d| *d as u32).sum::<u32>(), 1000);
    }

    #[test]
    fn frames_and_timing_read_back() {
        let a = Image::new(2, 2, vec![255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, 9, 9, 9, 255]).unwrap();
        let b = Image::new(2, 2, vec![1; 16]).unwrap();
        let bytes = encode_apng(&[&a, &b], 10.0, false).unwrap();
        let (plays, delays, frames) = read_apng(&bytes).unwrap();
        assert_eq!(plays, 1);
        assert_eq!(delays, vec![(100, 1000), (100, 1000)]);
        assert_eq!(frames, vec![a, b]);
    }
}
