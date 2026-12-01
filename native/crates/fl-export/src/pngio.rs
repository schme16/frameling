//! PNG pictures: straight (not premultiplied) 8-bit RGBA, the way the renderer and the goldens hold them.

use anyhow::{anyhow, Result};
use fl_render::golden::Image;

/// A picture as PNG bytes.
pub fn encode_png(img: &Image) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(img.rgba.len() / 3 + 256);
    let mut enc = png::Encoder::new(&mut out, img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    // Fast is plenty: a long sequence is mostly waiting on the drawing, and these files are made to be used, not to be small.
    enc.set_compression(png::Compression::Fast);
    let mut w = enc.write_header().map_err(|e| anyhow!("PNG header: {e}"))?;
    w.write_image_data(&img.rgba).map_err(|e| anyhow!("PNG data: {e}"))?;
    w.finish().map_err(|e| anyhow!("PNG end: {e}"))?;
    Ok(out)
}

/// A PNG (any colour type) as straight RGBA.
pub fn decode_png(bytes: &[u8]) -> Result<Image> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().map_err(|e| anyhow!("PNG: {e}"))?;
    let mut buf = vec![0u8; r.output_buffer_size().ok_or_else(|| anyhow!("PNG too big"))?];
    let info = r.next_frame(&mut buf).map_err(|e| anyhow!("PNG: {e}"))?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf.chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Indexed => return Err(anyhow!("an indexed PNG was not expanded")),
    };
    Image::new(info.width, info.height, rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_comes_back_as_it_went_in() {
        let img = Image::new(3, 2, (0..24).map(|i| (i * 9) as u8).collect()).unwrap();
        let back = decode_png(&encode_png(&img).unwrap()).unwrap();
        assert_eq!(back, img);
    }
}
