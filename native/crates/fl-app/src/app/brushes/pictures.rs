//! Picture tips, grain and dual dots from a picture file (`src/dab/pictureTip.ts`, `texturePick.ts`, `src/brushes/imageIn.ts`, `tipEdit.ts`): pick
//! a file, read it with the size checks first (it is a stranger's file, so the size is looked at before anything is made for it), and boil it
//! down to a 32 by 32 tip or a 64 by 64 texture. Says in plain words what went wrong.

use super::translate::soft_picture;
use super::Library;
use crate::app::ask::{Kind, ToastOpts};
use serde_json::{json, Value};

/// The biggest file that is read at all.
pub const MAX_IMAGE_BYTES: u64 = 12 * 1024 * 1024;
/// The most pixels one side may have, and the most there may be in all.
pub const MAX_IMAGE_SIDE: usize = 8192;
pub const MAX_IMAGE_PIXELS: usize = 16_000_000;
/// The biggest tip grid, and the biggest texture.
pub const MAX_GRID: usize = 32;
pub const MAX_TEXTURE_SIDE: usize = 64;

/// A picture as RGBA, read from a file the person picked.
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// Reads the bytes of a picture file with the size checks: its size is looked at first, and the picture is refused before anything is made for it.
pub fn read_image(bytes: &[u8]) -> Result<Image, String> {
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return Err("That picture file is too big. Pick one under 12 MB.".into());
    }
    let p = fl_import::picture::decode_picture(bytes).map_err(|e| e.0)?;
    if p.width > MAX_IMAGE_SIDE || p.height > MAX_IMAGE_SIDE || p.width * p.height > MAX_IMAGE_PIXELS {
        return Err("That picture is too big to use here. Pick a smaller one.".into());
    }
    let first = p.frames.into_iter().next().ok_or("There is nothing in that picture.")?;
    Ok(Image { width: p.width, height: p.height, rgba: first.pixels })
}

fn pick_file() -> Option<std::path::PathBuf> {
    rfd::FileDialog::new().add_filter("Pictures", &["png", "apng", "gif", "webp", "jpg", "jpeg", "bmp"]).set_title("Pick a picture").pick_file()
}

/// A texture picture (lightness, 64 by 64 at most) from a picture, or a plain reason it will not do.
pub fn texture_from_image(img: &Image) -> Result<Value, String> {
    fl_import::brushes::procreate::picture_from_pixels(img.width, img.height, &img.rgba, MAX_TEXTURE_SIDE).ok_or_else(|| "That picture is one flat shade, so it would make no texture. Pick one with some light and dark in it.".to_string())
}

/// A picture as a soft tip of at most 32 by 32, each cell the average of the patch under it: how much paint is the picture's own see-through,
/// or, for a solid picture, how dark it is (the dark parts are the brush).
pub fn tip_from_image(img: &Image) -> Option<Value> {
    let (w, h) = (img.width, img.height);
    let longer = w.max(h);
    let f = if longer > MAX_GRID { MAX_GRID as f64 / longer as f64 } else { 1.0 };
    let (gw, gh) = (((w as f64 * f).round() as usize).max(1), ((h as f64 * f).round() as usize).max(1));
    let has_clear = img.rgba.chunks_exact(4).any(|p| p[3] < 255);
    let mut amount = vec![0.0f64; gw * gh];
    for cy in 0..gh {
        let (y0, y1) = (cy * h / gh, ((cy + 1) * h / gh).max(cy * h / gh + 1));
        for cx in 0..gw {
            let (x0, x1) = (cx * w / gw, ((cx + 1) * w / gw).max(cx * w / gw + 1));
            let (mut l, mut a, mut n) = (0.0, 0.0, 0.0);
            for y in y0..y1.min(h) {
                for x in x0..x1.min(w) {
                    let i = (y * w + x) * 4;
                    let pa = img.rgba[i + 3] as f64;
                    a += pa;
                    l += (0.2126 * img.rgba[i] as f64 + 0.7152 * img.rgba[i + 1] as f64 + 0.0722 * img.rgba[i + 2] as f64) * (pa / 255.0);
                    n += 1.0;
                }
            }
            if n > 0.0 {
                amount[cy * gw + cx] = if has_clear { (a / n) / 255.0 } else { (255.0 - l / n) / 255.0 };
            }
        }
    }
    if amount.iter().all(|a| *a < 0.05) {
        return None;
    }
    Some(soft_picture(gw, gh, |x, y| amount[y * gw + x]))
}

impl Library {
    fn warn(&self, m: &str) {
        self.asks.toast(m, ToastOpts { kind: Some(Kind::Warn), duration_ms: Some(8000), ..Default::default() });
    }

    /// Asks for a picture file and reads it. None when cancelled or when it would not do (and says why).
    fn ask_image(&self) -> Option<Image> {
        let path = pick_file()?;
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(_) => {
                self.warn("That picture could not be used.");
                return None;
            }
        };
        match read_image(&bytes) {
            Ok(i) => Some(i),
            Err(e) => {
                self.warn(&e);
                None
            }
        }
    }

    fn set_fields(&self, fields: &[(&str, Value)]) {
        if let Ok(mut t) = self.tools.try_borrow_mut() {
            t.set_brush_fields(fields);
        }
    }

    /// Asks for a picture and makes it the paper the brush catches on (it catches on the light parts). Switches grain on if it was off.
    pub fn grain_from_picture(&self) -> bool {
        let Some(img) = self.ask_image() else { return false };
        match texture_from_image(&img) {
            Ok(pic) => {
                let mut g = self.tools.try_borrow().map(|t| t.brush["grain"].clone()).unwrap_or(Value::Null);
                if !g.is_object() {
                    g = json!({"depth": 0.8, "scale": 1, "moving": false});
                }
                g["picture"] = pic;
                self.set_fields(&[("grain", g)]);
                true
            }
            Err(e) => {
                self.warn(&e);
                false
            }
        }
    }

    /// Asks for a picture and makes it the dots of the dual tip: the brush only paints where the darkest parts of the picture are.
    pub fn dual_from_picture(&self) -> bool {
        let Some(img) = self.ask_image() else { return false };
        match texture_from_image(&img) {
            Ok(pic) => {
                let mut d = self.tools.try_borrow().map(|t| t.brush["dual"].clone()).unwrap_or(Value::Null);
                if !d.is_object() {
                    d = json!({"tip": "round", "size": 3, "density": 0.4, "cut": false});
                }
                d["picture"] = pic;
                d["scale"] = json!(1);
                self.set_fields(&[("dual", d)]);
                true
            }
            Err(e) => {
                self.warn(&e);
                false
            }
        }
    }

    /// Asks for a picture file and makes a tip of it, shrunk to fit 32 by 32. A first picture also sets the size that puts it down pixel for
    /// pixel, with the dabs side by side.
    pub fn tip_from_file(&self) -> bool {
        let Some(img) = self.ask_image() else { return false };
        let Some(pic) = tip_from_image(&img) else {
            self.warn("There is nothing in that picture to paint with: it is all clear, or all one flat shade.");
            return false;
        };
        let had = self.has_picture_tip();
        let size = pic["w"].as_f64().unwrap_or(1.0).max(pic["h"].as_f64().unwrap_or(1.0));
        let mut f: Vec<(&str, Value)> = vec![("tip", json!("picture")), ("picture", pic)];
        if !had {
            f.push(("size", json!(size)));
            f.push(("spacing", json!(1)));
        }
        self.set_fields(&f);
        true
    }

    /// The picture tip: back to the picture the brush has, or, with none yet, a picture from a file.
    pub fn tip_picture(&self) -> bool {
        let has = self.tools.try_borrow().is_ok_and(|t| t.brush["picture"].is_object());
        if has {
            self.set_fields(&[("tip", json!("picture"))]);
            return true;
        }
        self.tip_from_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: usize, h: usize, f: impl Fn(usize, usize) -> u8) -> Image {
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let v = f(x, y);
                rgba.extend_from_slice(&[v, v, v, 255]);
            }
        }
        Image { width: w, height: h, rgba }
    }

    #[test]
    fn a_dark_shape_on_light_becomes_the_tip_and_a_flat_picture_does_not() {
        let img = solid(64, 64, |x, y| if (x as i32 - 32).pow(2) + (y as i32 - 32).pow(2) < 400 { 10 } else { 245 });
        let tip = tip_from_image(&img).expect("a tip");
        assert_eq!((tip["w"].as_u64(), tip["h"].as_u64()), (Some(32), Some(32)));
        assert_eq!(tip["soft"], true);
        let cells = tip["cells"].as_array().unwrap();
        assert!(cells[16 * 32 + 16].as_u64().unwrap() >= 7, "the middle is full paint");
        assert_eq!(cells[0].as_u64(), Some(0), "the corner is clear");
        assert!(tip_from_image(&solid(8, 8, |_, _| 255)).is_none(), "a white picture has nothing to paint with");
    }

    #[test]
    fn a_picture_with_light_and_dark_makes_a_texture_and_a_flat_one_does_not() {
        let img = solid(64, 64, |x, _| if x % 8 < 4 { 0 } else { 255 });
        let t = texture_from_image(&img).expect("a texture");
        assert_eq!(t["side"].as_u64(), Some(64));
        assert!(texture_from_image(&solid(64, 64, |_, _| 128)).is_err());
    }

    #[test]
    fn a_file_over_the_size_limits_is_refused_before_it_is_read() {
        assert!(read_image(&vec![0u8; MAX_IMAGE_BYTES as usize + 1]).is_err());
        assert!(read_image(b"not a picture").is_err());
    }
}
