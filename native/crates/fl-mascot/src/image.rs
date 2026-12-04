//! Plain RGBA pictures and the few things the builder does to them: copy, paste, scale by a whole number, slide, lay one
//! over another (with an opacity and a blend mode), and read and write PNG.

use fl_dab::blend::{BRUSH_BLENDS, blend_paint};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Img {
    pub w: usize,
    pub h: usize,
    /// Straight (not premultiplied) RGBA bytes, row by row.
    pub px: Vec<u8>,
}

impl Img {
    pub fn blank(w: usize, h: usize) -> Img {
        Img { w, h, px: vec![0; w * h * 4] }
    }

    /// A w x h block copied out at x, y.
    pub fn crop(&self, x: usize, y: usize, w: usize, h: usize) -> Img {
        let mut out = Img::blank(w, h);
        for r in 0..h {
            let from = ((y + r) * self.w + x) * 4;
            out.px[r * w * 4..(r + 1) * w * 4].copy_from_slice(&self.px[from..from + w * 4]);
        }
        out
    }

    /// `src` pasted at x, y, replacing what was there.
    pub fn paste(&mut self, src: &Img, x: usize, y: usize) {
        for r in 0..src.h {
            let to = ((y + r) * self.w + x) * 4;
            self.px[to..to + src.w * 4].copy_from_slice(&src.px[r * src.w * 4..(r + 1) * src.w * 4]);
        }
    }

    /// Nearest-neighbour scale by a number (a whole one for every picture the builder makes).
    pub fn scale(&self, k: f64) -> Img {
        if k == 1.0 {
            return self.clone();
        }
        let (w, h) = ((self.w as f64 * k) as usize, (self.h as f64 * k) as usize);
        let mut out = Img::blank(w, h);
        for y in 0..h {
            let row = (y as f64 / k).floor() as usize * self.w;
            for x in 0..w {
                let from = (row + (x as f64 / k).floor() as usize) * 4;
                out.px[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&self.px[from..from + 4]);
            }
        }
        out
    }

    /// Moved by (dx, dy): what slides off the edge is lost and what slides in is clear.
    pub fn shifted(&self, dx: i64, dy: i64) -> Img {
        let mut out = Img::blank(self.w, self.h);
        let (w, h) = (self.w as i64, self.h as i64);
        let (x0, x1) = (dx.max(0), w.min(w + dx));
        if x1 <= x0 {
            return out;
        }
        for y in dy.max(0)..h.min(h + dy) {
            let from = (((y - dy) * w + (x0 - dx)) * 4) as usize;
            let to = ((y * w + x0) * 4) as usize;
            let n = ((x1 - x0) * 4) as usize;
            out.px[to..to + n].copy_from_slice(&self.px[from..from + n]);
        }
        out
    }
}

/// JavaScript's `Math.round`: halves go up.
pub fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// Source-over, straight alpha. A fully opaque or fully clear source pixel copies exactly, so one layer comes out unchanged.
pub fn over(dst: &mut Img, src: &Img, opacity: f64) {
    for (d, s) in dst.px.chunks_exact_mut(4).zip(src.px.chunks_exact(4)) {
        let sa = (s[3] as f64 / 255.0) * opacity;
        if sa <= 0.0 {
            continue;
        }
        if sa >= 1.0 {
            d[..3].copy_from_slice(&s[..3]);
            d[3] = 255;
            continue;
        }
        let da = d[3] as f64 / 255.0;
        let a = sa + da * (1.0 - sa);
        for c in 0..3 {
            d[c] = js_round((s[c] as f64 * sa + d[c] as f64 * da * (1.0 - sa)) / a).clamp(0.0, 255.0) as u8;
        }
        d[3] = js_round(a * 255.0).clamp(0.0, 255.0) as u8;
    }
}

/// The canvas's "lighter": premultiplied colours add, held to what the alpha allows.
fn add(dst: &mut Img, src: &Img, opacity: f64) {
    let byte = |x: f64| (x * 255.0 + 0.5 + 1e-3).floor().clamp(0.0, 255.0) as u8;
    for (d, s) in dst.px.chunks_exact_mut(4).zip(src.px.chunks_exact(4)) {
        let a_s = (s[3] as f64 / 255.0) * opacity;
        if a_s <= 0.0 {
            continue;
        }
        let ab = d[3] as f64 / 255.0;
        let ar = (a_s + ab).min(1.0);
        for c in 0..3 {
            d[c] = if ar > 0.0 { byte(ar.min((s[c] as f64 / 255.0) * a_s + (d[c] as f64 / 255.0) * ab) / ar) } else { 0 };
        }
        d[3] = byte(ar);
    }
}

/// `src` put over `dst` the way a layer or a folder is: with its opacity and its blend mode ("normal" or none is plain over).
pub fn mix(dst: &mut Img, src: &Img, opacity: f64, blend: Option<&str>) {
    match blend.unwrap_or("normal") {
        "normal" => over(dst, src, opacity),
        "add" => add(dst, src, opacity),
        name => {
            // A mode the builder does not know is drawn as normal, like the canvas does for one it cannot read.
            let Some((_, mode)) = BRUSH_BLENDS.iter().find(|(n, _)| *n == name) else { return over(dst, src, opacity) };
            for (d, s) in dst.px.chunks_exact_mut(4).zip(src.px.chunks_exact(4)) {
                let base = [d[0], d[1], d[2], d[3]];
                let mut out = base;
                blend_paint(*mode, &base, &[s[0] as f64, s[1] as f64, s[2] as f64, s[3] as f64], opacity, &mut out);
                d.copy_from_slice(&out);
            }
        }
    }
}

pub fn encode_png(img: &Img) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, img.w as u32, img.h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(&img.px).map_err(|e| e.to_string())?;
    w.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

/// Reads a PNG as straight RGBA bytes (any colour type, 8 or 16 bit, is brought to 8-bit RGBA).
pub fn decode_png(bytes: &[u8]) -> Result<Img, String> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; r.output_buffer_size().ok_or("The PNG picture is too big")?];
    let info = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    buf.truncate(info.buffer_size());
    let (w, h) = (info.width as usize, info.height as usize);
    let px = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf.chunks_exact(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        png::ColorType::Indexed => return Err("An indexed PNG was not expanded".into()),
    };
    Ok(Img { w, h, px })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: usize, h: usize, c: [u8; 4]) -> Img {
        Img { w, h, px: c.iter().copied().cycle().take(w * h * 4).collect() }
    }

    #[test]
    fn scale_by_whole_numbers_repeats_pixels() {
        let img = Img { w: 2, h: 1, px: vec![1, 2, 3, 255, 9, 8, 7, 255] };
        let big = img.scale(2.0);
        assert_eq!((big.w, big.h), (4, 2));
        assert_eq!(&big.px[0..4], &[1, 2, 3, 255]);
        assert_eq!(&big.px[4..8], &[1, 2, 3, 255]);
        assert_eq!(&big.px[8..12], &[9, 8, 7, 255]);
        assert_eq!(&big.px[(4 * 4)..(4 * 4 + 4)], &[1, 2, 3, 255], "second row repeats the first");
        assert_eq!(img.scale(1.0), img);
    }

    #[test]
    fn shifted_loses_what_slides_off_and_fills_with_clear() {
        let img = Img { w: 3, h: 1, px: vec![1, 1, 1, 255, 2, 2, 2, 255, 3, 3, 3, 255] };
        let right = img.shifted(1, 0);
        assert_eq!(right.px, vec![0, 0, 0, 0, 1, 1, 1, 255, 2, 2, 2, 255]);
        let left = img.shifted(-2, 0);
        assert_eq!(left.px, vec![3, 3, 3, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(img.shifted(5, 0).px, vec![0; 12]);
        assert_eq!(img.shifted(0, 1).px, vec![0; 12]);
    }

    #[test]
    fn crop_and_paste_round_trip() {
        let mut sheet = Img::blank(4, 2);
        sheet.paste(&solid(2, 2, [5, 6, 7, 255]), 2, 0);
        assert_eq!(sheet.crop(2, 0, 2, 2), solid(2, 2, [5, 6, 7, 255]));
        assert_eq!(sheet.crop(0, 0, 2, 2), Img::blank(2, 2));
    }

    #[test]
    fn over_copies_opaque_and_clear_exactly_and_mixes_the_rest() {
        let mut d = solid(1, 1, [10, 20, 30, 255]);
        over(&mut d, &solid(1, 1, [0, 0, 0, 0]), 1.0);
        assert_eq!(d.px, vec![10, 20, 30, 255]);
        over(&mut d, &solid(1, 1, [200, 100, 50, 255]), 1.0);
        assert_eq!(d.px, vec![200, 100, 50, 255]);
        // half of white over black
        let mut d = solid(1, 1, [0, 0, 0, 255]);
        over(&mut d, &solid(1, 1, [255, 255, 255, 255]), 0.5);
        assert_eq!(d.px, vec![128, 128, 128, 255]);
        // over an empty pixel the colour stays and the alpha is the source's
        let mut d = Img::blank(1, 1);
        over(&mut d, &solid(1, 1, [255, 0, 0, 255]), 0.5);
        assert_eq!(d.px, vec![255, 0, 0, 128]);
    }

    #[test]
    fn multiply_darkens_and_unknown_modes_are_plain_over() {
        let mut d = solid(1, 1, [200, 200, 200, 255]);
        mix(&mut d, &solid(1, 1, [128, 128, 128, 255]), 1.0, Some("multiply"));
        assert_eq!(d.px, vec![100, 100, 100, 255]);
        let mut d = solid(1, 1, [200, 200, 200, 255]);
        mix(&mut d, &solid(1, 1, [1, 2, 3, 255]), 1.0, Some("no-such-mode"));
        assert_eq!(d.px, vec![1, 2, 3, 255]);
    }

    #[test]
    fn png_round_trips() {
        let img = Img { w: 2, h: 2, px: (0..16).map(|i| (i * 13) as u8).collect() };
        assert_eq!(decode_png(&encode_png(&img).unwrap()).unwrap(), img);
    }
}
