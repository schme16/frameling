//! The finished video (`src/timelapse/export.ts`): the kept pictures handed to the same MP4, WebM and GIF writers the Export window uses,
//! so the result is a normal Frameling export (H.264 for MP4, even sizes, the usual colours). Which picture fills each frame, and the
//! sizes, are `fl_export::timelapse` (held to today's). Runs on a worker thread.

use super::library;
use fl_export::run::Progress;
use fl_export::stills::decode_webp;
use fl_export::timelapse::{export_size, fps_for, timing, Kept, Kind};
use fl_render::golden::Image;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

pub struct Request {
    pub kind: Kind,
    /// About this many seconds, or None for every picture once.
    pub seconds: Option<f64>,
    pub pictures: Vec<Kept>,
    pub target: PathBuf,
}

pub enum Stop {
    Cancelled,
    Problem(String),
}

impl From<anyhow::Error> for Stop {
    fn from(e: anyhow::Error) -> Stop {
        Stop::Problem(e.to_string())
    }
}

/// The picture at a size: as it is, or smoothed down (a GIF is made smaller).
fn resized(img: Image, w: u32, h: u32) -> Image {
    if (img.width, img.height) == (w, h) {
        return img;
    }
    let mut out = vec![0u8; w as usize * h as usize * 4];
    let (sx, sy) = (img.width as f64 / w as f64, img.height as f64 / h as f64);
    let at = |x: i64, y: i64, c: usize| img.rgba[((y.clamp(0, img.height as i64 - 1) * img.width as i64 + x.clamp(0, img.width as i64 - 1)) * 4) as usize + c] as f64;
    for y in 0..h as usize {
        for x in 0..w as usize {
            let (fx, fy) = ((x as f64 + 0.5) * sx - 0.5, (y as f64 + 0.5) * sy - 0.5);
            let (x0, y0) = (fx.floor() as i64, fy.floor() as i64);
            let (tx, ty) = (fx - x0 as f64, fy - y0 as f64);
            for c in 0..4 {
                let top = at(x0, y0, c) * (1.0 - tx) + at(x0 + 1, y0, c) * tx;
                let bottom = at(x0, y0 + 1, c) * (1.0 - tx) + at(x0 + 1, y0 + 1, c) * tx;
                out[(y * w as usize + x) * 4 + c] = (top * (1.0 - ty) + bottom * ty).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Image { width: w, height: h, rgba: out }
}

fn load(p: &Kept) -> Result<Image, Stop> {
    let gone = || Stop::Problem("A picture of the timelapse has gone missing, so the video cannot be made. Record it again.".into());
    decode_webp(&library::read(&p.id).ok_or_else(gone)?).ok_or_else(gone)
}

/// Makes the file at `req.target`.
pub fn make(req: &Request, progress: &Mutex<Progress>, cancel: &AtomicBool, wake: &egui::Context) -> Result<(), Stop> {
    let say = |done: usize, total: usize, label: &str| {
        *progress.lock().unwrap() = Progress { done, total, label: label.to_string() };
        wake.request_repaint();
    };
    let first = req.pictures.first().ok_or_else(|| Stop::Problem("There is nothing recorded yet.".into()))?;
    let gone = || Stop::Problem("The pictures of the timelapse have gone missing. Record it again.".into());
    let probe = decode_webp(&library::read(&first.id).ok_or_else(gone)?).ok_or_else(gone)?;
    let (w, h) = export_size(probe.width, probe.height, req.kind);
    let fps = fps_for(req.kind);
    let t = timing(req.pictures.len(), req.seconds, fps);
    let total = t.indices.len();
    // Held pictures come in a row, so the last one is kept.
    let mut last: Option<(usize, Image)> = None;
    let mut frame = |i: usize| -> Result<Image, Stop> {
        let idx = t.indices[i];
        if let Some((li, img)) = &last {
            if *li == idx {
                return Ok(img.clone());
            }
        }
        let img = resized(load(&req.pictures[idx])?, w, h);
        last = Some((idx, img.clone()));
        Ok(img)
    };
    match req.kind {
        Kind::Gif => {
            let mut frames: Vec<Image> = Vec::with_capacity(total);
            for i in 0..total {
                if cancel.load(Ordering::Relaxed) {
                    return Err(Stop::Cancelled);
                }
                say(i, total, &format!("Reading picture {} of {total}", i + 1));
                frames.push(frame(i)?);
            }
            say(total, total, "Making the GIF");
            let refs: Vec<&[u8]> = frames.iter().map(|f| f.rgba.as_slice()).collect();
            let bytes = fl_export::gif::encode_gif(&refs, fl_export::gif::GifOptions { width: w, height: h, fps, r#loop: true, transparent: false, dither: false });
            std::fs::write(&req.target, bytes).map_err(|e| Stop::Problem(format!("The file could not be saved: {e}")))?;
        }
        Kind::Mp4 | Kind::Webm => {
            use fl_export::video::{ffmpeg, scratch_file, support, Encoder, Job};
            let id = req.kind.id();
            let sup = support(id, "av1", false).map_err(Stop::Problem)?;
            let f = ffmpeg().ok_or_else(|| Stop::Problem("Video needs FFmpeg, a free video tool. Install it from ffmpeg.org, then try again. GIF will do for now.".into()))?;
            let scratch = scratch_file(id);
            let job = Job { format: id, width: w, height: h, fps, frames: total, support: &sup, alpha: false, sounds: None };
            let mut enc = Encoder::start(f, &job, &scratch)?;
            for i in 0..total {
                if cancel.load(Ordering::Relaxed) {
                    enc.cancel();
                    return Err(Stop::Cancelled);
                }
                say(i, total, &format!("Drawing frame {} of {total}", i + 1));
                let img = match frame(i) {
                    Ok(img) => img,
                    Err(e) => {
                        enc.cancel();
                        return Err(e);
                    }
                };
                if let Err(e) = enc.add(&img.rgba) {
                    let _ = std::fs::remove_file(&scratch);
                    return Err(e.into());
                }
            }
            say(total, total, "Finishing the video");
            if let Err(e) = enc.finish() {
                let _ = std::fs::remove_file(&scratch);
                return Err(e.into());
            }
            let moved = std::fs::rename(&scratch, &req.target).or_else(|_| std::fs::copy(&scratch, &req.target).map(|_| ()));
            let _ = std::fs::remove_file(&scratch);
            moved.map_err(|e| Stop::Problem(format!("The file could not be saved: {e}")))?;
        }
    }
    Ok(())
}
