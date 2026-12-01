//! The little picture inside a `.frameling` file (`preview.png`), for the lists. Reading one opens the zip's directory at the end
//! of the file and the one entry, never the drawing (`embeddedPreview` in `src/main/preview.ts`). Done on a worker, a file at a
//! time, so a list never waits on the slowest disk.

use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

/// A picture bigger than this is not a preview, whatever the file says.
const MAX_PREVIEW_BYTES: u64 = 120_000;

/// The file's own preview, decoded. None when it has none or it can't be read as one.
pub fn embedded_preview(file: &Path) -> Option<ColorImage> {
    let f = std::fs::File::open(file).ok()?;
    let mut z = zip::ZipArchive::new(f).ok()?;
    let mut entry = z.by_name("preview.png").ok()?;
    if entry.size() > MAX_PREVIEW_BYTES * 4 {
        return None;
    }
    let mut bytes = Vec::new();
    entry.by_ref().take(MAX_PREVIEW_BYTES * 4).read_to_end(&mut bytes).ok()?;
    decode_png(&bytes)
}

/// A PNG as a picture for the screen.
pub fn decode_png(bytes: &[u8]) -> Option<ColorImage> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => buf[..info.buffer_size()].to_vec(),
        png::ColorType::Rgb => buf[..info.buffer_size()].chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf[..info.buffer_size()].chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => buf[..info.buffer_size()].iter().flat_map(|&g| [g, g, g, 255]).collect(),
        _ => return None,
    };
    (rgba.len() == w * h * 4 && w > 0 && h > 0 && w <= 2048 && h <= 2048).then(|| ColorImage::from_rgba_unmultiplied([w, h], &rgba))
}

/// Pictures for a list of files, arriving one at a time.
pub struct Pictures {
    rx: Receiver<(usize, Option<ColorImage>)>,
    pub textures: Vec<Option<TextureHandle>>,
    pub settled: Vec<bool>,
}

impl Pictures {
    pub fn empty() -> Pictures {
        Pictures { rx: channel().1, textures: Vec::new(), settled: Vec::new() }
    }

    pub fn start(ctx: &Context, files: Vec<PathBuf>) -> Pictures {
        let n = files.len();
        let (tx, rx) = channel();
        let wake = ctx.clone();
        std::thread::Builder::new()
            .name("list pictures".into())
            .spawn(move || {
                for (i, f) in files.iter().enumerate() {
                    let img = embedded_preview(f);
                    if tx.send((i, img)).is_err() {
                        return;
                    }
                    wake.request_repaint();
                }
            })
            .ok();
        Pictures { rx, textures: vec![None; n], settled: vec![false; n] }
    }

    /// Takes what has arrived into textures.
    pub fn poll(&mut self, ctx: &Context) {
        while let Ok((i, img)) = self.rx.try_recv() {
            if let Some(img) = img {
                self.textures[i] = Some(ctx.load_texture(format!("list-picture-{i}"), img, TextureOptions::LINEAR));
            }
            self.settled[i] = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_saved_by_this_app_has_its_picture() {
        let (doc, blobs) = crate::app::files::templates::all().iter().find(|t| t.id == "bouncing-ball").unwrap().make();
        let bytes = fl_format::save::save_file(&doc, &blobs, "t", "2026-12-01T00:00:00.000Z", &fl_format::save::SaveOptions { preview: crate::app::files::saver::preview_png(&doc, &blobs, 0.0, &[160.0], 40_000).as_deref(), history: None }).unwrap();
        let path = std::env::temp_dir().join(format!("fl-pic-{}.frameling", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let img = embedded_preview(&path).expect("a picture inside");
        assert_eq!(img.size, [160, 90]);
        std::fs::remove_file(&path).unwrap();
        assert!(embedded_preview(&path).is_none());
    }

    #[test]
    fn png_decoding_reads_electrons_thumbnails() {
        let url = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";
        let bytes = crate::app::files::b64::data_url_bytes(url).unwrap();
        let img = decode_png(&bytes).expect("a one pixel picture");
        assert_eq!(img.size, [1, 1]);
    }
}
